# SPDX-License-Identifier: Apache-2.0
# Records each private test home that appears in the folder, from outside the test.
import os, sys, time
folder, out = sys.argv[1:3]; seen = []
while True:
    for name in os.listdir(folder):
        if name.startswith('.tmp') and name not in seen:
            seen.append(name)
            with open(out, 'a') as f: f.write(f'{time.time():.4f} {name}\n')
    time.sleep(0.0002)
