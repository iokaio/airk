# SPDX-License-Identifier: Apache-2.0
# Records from outside, by size only, when the private startup file of a test changes.
import os, sys, time
folder, out = sys.argv[1:3]; known, sizes = {}, {}
def find(top, depth=4):
    try: entries = list(os.scandir(top))
    except OSError: return None
    for e in entries:
        if e.name == 'login-home': return e.path
    for e in entries:
        if depth and e.is_dir(follow_symlinks=False):
            got = find(e.path, depth - 1)
            if got: return got
while True:
    for name in os.listdir(folder):
        if not name.startswith('.tmp'): continue
        if name not in known:
            got = find(os.path.join(folder, name))
            if not got: continue
            known[name] = got
        try: size = os.stat(os.path.join(known[name], '.zprofile')).st_size
        except OSError: continue
        if sizes.get(name) != size:
            sizes[name] = size
            with open(out, 'a') as f: f.write(f'{time.time():.4f} {name} .zprofile {size} bytes\n')
    time.sleep(0.002)
