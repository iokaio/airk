# Large folder for timing

`make.py` writes a synthetic folder of about 110,000 files and 7 GB. It shows how long AIRK needs to measure a folder that is over the size limits. It holds no private data, and the same options always give the same files.

1. Check that the drive has at least 10 GB more than its free-space floor.
2. Write the folder outside every Git checkout, so that no ignore rule of a parent applies:

   ```powershell
   python scripts/dev/size-fixture/make.py "$env:TEMP\airk-size-fixture"
   ```

3. Measure it. The test prints the time and the sizes of both passes, first names only and then names and contents:

   ```powershell
   $env:AIRK_SIZE_FIXTURE = "$env:TEMP\airk-size-fixture"
   cargo test --release -p airk-ingest --lib --locked timing_of_a_large_folder -- --ignored --nocapture
   ```

4. Delete the folder.

The first run after writing the files reads them from memory, so a drive that has to read them again needs longer. Say which of the two you measured.
