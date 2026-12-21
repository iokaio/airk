# Installation guide source

`installation.md` and `upgrades.md` are the one source of the setup and upgrade
instructions that ship in every package. `scripts/install_guide.py` reads them
and writes:

- `installer/guide.md` in each VS Code package
- `GUIDE.txt` beside the Linux and macOS installers, and the guide page that
  the Windows installer shows before it changes anything
- `README.txt` and `manual.html` at the root of each portable ZIP

The release downloads page links the same versioned text. AIRK Help uses the
topics `installation` and `upgrades`.

Write one paragraph or list item per line. The only markup is `#` headings,
`-` and numbered lists, and fenced commands. `@VERSION@` is the only
placeholder. Name a command only when the shipped CLI accepts it.
