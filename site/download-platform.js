// SPDX-License-Identifier: Apache-2.0

(() => {
  const { userAgent, userAgentData, maxTouchPoints } = navigator;
  // Desktop-mode phones and tablets can still report a desktop platform.
  if (userAgentData?.mobile || /\b(Android|CrOS|Mobile|Tablet|iPhone|iPad|iPod)\b/i.test(userAgent)) return;

  const hints = new Map([
    ['Windows', 'win32'],
    ['macOS', 'darwin'],
    ['Linux', 'linux'],
  ]);
  const reported = userAgentData?.platform;
  let platform;
  if (reported) {
    platform = hints.get(reported);
  } else if (/\bWindows NT\b/i.test(userAgent)) {
    platform = 'win32';
  } else if (/\bMacintosh\b/i.test(userAgent)) {
    platform = 'darwin';
  } else if (/\bLinux\b/i.test(userAgent)) {
    platform = 'linux';
  }
  // Tablets can report a Mac or Linux desktop. Windows also has touch laptops.
  if (!platform || (platform !== 'win32' && maxTouchPoints > 1)) return;
  if (platform === 'linux' && /\b(?:aarch64|arm(?:64|v\d+[a-z]*)?)\b/i.test(userAgent)) return;

  for (const card of document.querySelectorAll('#downloads [data-download-platform]')) {
    if (card.dataset.downloadPlatform === platform) {
      card.classList.add('is-suggested');
      card.querySelector('.download-suggestion').hidden = false;
    }
  }
})();
