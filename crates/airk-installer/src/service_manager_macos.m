// SPDX-License-Identifier: Apache-2.0
// Bundle-scoped OS operations only. No label-based launchctl mutation or old-job adoption.
#import <Foundation/Foundation.h>
#import <ServiceManagement/ServiceManagement.h>
#include <stdint.h>
#include <errno.h>
#include <stdlib.h>

static BOOL releaseVersion(NSString *version, unsigned long long values[3]) {
    if (![version isKindOfClass:[NSString class]] || version.length > 64) return NO;
    NSArray<NSString *> *parts = [version componentsSeparatedByString:@"."];
    if (parts.count != 3) return NO;
    for (NSUInteger index = 0; index < 3; index++) {
        NSString *part = parts[index];
        if (part.length == 0 || (part.length > 1 && [part hasPrefix:@"0"])) return NO;
        const char *bytes = part.UTF8String;
        for (NSUInteger digit = 0; digit < part.length; digit++) {
            if (bytes[digit] < '0' || bytes[digit] > '9') return NO;
        }
        errno = 0;
        char *end = NULL;
        values[index] = strtoull(bytes, &end, 10);
        if (errno != 0 || end == bytes || *end != '\0') return NO;
    }
    return YES;
}

static BOOL atLeast(const unsigned long long values[3], unsigned long long major,
                    unsigned long long minor, unsigned long long patch) {
    if (values[0] != major) return values[0] > major;
    if (values[1] != minor) return values[1] > minor;
    return values[2] >= patch;
}

// Historical sealed definitions keep their decoder; new registrations launch
// the selected main as the service itself, without a foreground child wrapper.
static NSString *loginEntry(const unsigned long long values[3]) {
    return atLeast(values, 1, 8, 14) ? @"login-serve" : @"login-foreground";
}

// Until 1.10.4 the entry was Background, which limits the service's CPU and
// disk use to a small part of what a normal start has.
static NSString *processType(int split, const unsigned long long values[3]) {
    return split == 1 && atLeast(values, 1, 10, 4) ? @"Interactive" : @"Background";
}

int airk_macos_login(int action, int split, const char *plist_name, const char *expected_bundle,
                     int *observed, int64_t *error_code) {
    @autoreleasepool {
        *observed = -1;
        *error_code = 0;
        if (@available(macOS 13.0, *)) {
            NSString *plist = [NSString stringWithUTF8String:plist_name];
            NSString *expected = [NSString stringWithUTF8String:expected_bundle];
            NSBundle *bundle = [NSBundle mainBundle];
            NSString *version = bundle.infoDictionary[@"CFBundleVersion"];
            unsigned long long release[3];
            BOOL released = releaseVersion(version, release);
            NSString *executable = split == 1 ? @"airksvc" : @"airk";
            if ((split != 0 && split != 1) || expected == nil || plist == nil ||
                !released || ![version isEqual:bundle.infoDictionary[@"CFBundleShortVersionString"]] ||
                ![bundle.bundleIdentifier isEqualToString:@"io.iokaio.airk.service"] ||
                ![bundle.infoDictionary[@"CFBundleExecutable"] isEqualToString:executable] ||
                ![bundle.bundleURL.path.stringByResolvingSymlinksInPath isEqualToString:expected] ||
                !([plist isEqualToString:@"io.iokaio.airk.service.stable.plist"] ||
                  [plist isEqualToString:@"io.iokaio.airk.service.preview.plist"])) {
                return -2;
            }
            NSString *channel = [plist isEqualToString:@"io.iokaio.airk.service.stable.plist"] ? @"stable" : @"preview";
            NSURL *definitionURL = [bundle.bundleURL URLByAppendingPathComponent:
                [@"Contents/Library/LaunchAgents/" stringByAppendingString:plist]];
            NSDictionary *attributes = [[NSFileManager defaultManager] attributesOfItemAtPath:definitionURL.path error:NULL];
            NSNumber *definitionSize = attributes[NSFileSize];
            if (definitionSize == nil || definitionSize.unsignedLongLongValue > 16384) {
                return -2;
            }
            NSData *definitionData = [NSData dataWithContentsOfURL:definitionURL];
            if (definitionData == nil || definitionData.length > 16384) {
                return -2;
            }
            id definition = [NSPropertyListSerialization propertyListWithData:definitionData
                options:NSPropertyListImmutable format:NULL error:NULL];
            NSDictionary *expectedDefinition = @{
                @"Label": [@"io.iokaio.airk.service." stringByAppendingString:channel],
                @"BundleProgram": [@"Contents/MacOS/" stringByAppendingString:executable],
                @"ProgramArguments": split == 1 ? @[executable, @"__airk_role", @"service-login-current"] : @[@"airk", @"runtime", loginEntry(release), @"--channel", channel],
                @"RunAtLoad": @YES, @"KeepAlive": @{@"SuccessfulExit": @NO},
                @"ThrottleInterval": @30, @"ProcessType": processType(split, release)
            };
            if (![definition isKindOfClass:[NSDictionary class]] ||
                ![(NSDictionary *)definition isEqualToDictionary:expectedDefinition]) {
                return -2;
            }
            SMAppService *service = [SMAppService agentServiceWithPlistName:plist];
            NSError *error = nil;
            BOOL success = YES;
            if (action == 1) {
                if (service.status == SMAppServiceStatusRequiresApproval) {
                    return -5;
                }
                success = [service registerAndReturnError:&error];
            } else if (action == 2) {
                success = [service unregisterAndReturnError:&error];
            } else if (action != 0) {
                return -2;
            }
            if (!success) {
                *error_code = (int64_t)error.code;
                return -3;
            }
            switch (service.status) {
                case SMAppServiceStatusNotRegistered: *observed = 0; break;
                case SMAppServiceStatusEnabled: *observed = 1; break;
                case SMAppServiceStatusRequiresApproval: *observed = 2; break;
                case SMAppServiceStatusNotFound: *observed = 3; break;
                default: return -4;
            }
            return 0;
        }
        return -1;
    }
}
