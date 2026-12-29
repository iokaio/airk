# Observe private Mac Setup tests

These optional scripts record what happened during a deliberate fault in
the Mac installer tests. They run outside the test process so that its standard
output still contains the result being checked.

Use one observer at a time. Give the selected test its own fresh, private
temporary directory. Use its real path for both the test's `TMPDIR` and the
observer's first argument. Keep the output file outside that directory.
Use only folders you own and control, with no links to other locations.
Never point these scripts at a home directory or a shared temporary directory.

Start the observer in a separate terminal before running the test. Set
`test_tmp` to the private test directory and `log` to a new log path.

```sh
python3 -B scripts/dev/mac-setup-observers/watch.py "$test_tmp" "$log"
```

Use [watch.py](watch.py) to see which temporary homes appeared during
`a_save_just_before_the_exchange_stays`. Each line records the time in Unix
seconds and a new name beginning with `.tmp`. To distinguish the two save
methods, also check which one the test ran first.

For `mac_continued_settlement_keeps_the_result_and_the_terminal_notice_apart`,
use [watch-profile.py](watch-profile.py) instead.

```sh
python3 -B scripts/dev/mac-setup-observers/watch-profile.py "$test_tmp" "$log"
```

This observer records the initial size of the private login home's
`.zprofile` and each change it sees, in bytes. It reads file metadata only.
The settlement test reads the saved receipt before the second Setup run
can edit this file. An edit therefore helps distinguish a later error
parsing standard output from an earlier error reading the receipt.

Stop the observer with Control-C as soon as the test ends. Verify that it
has exited before cleaning up. Keep the log with the private test results.
Polling can miss a short-lived directory or an edit. Use the log alongside
the test output and the exact source under test. A missing observation
cannot establish that an event never happened.
