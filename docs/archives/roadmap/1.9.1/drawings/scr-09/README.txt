SCR-09 terminal drawings

Each pair places the dispatched source under CURRENT next to the proposed
1.9.1 output under FINISHED. Each example labeled 120 or
80 columns uses that terminal width. Current panels reconstruct the relevant
behavior from f09b84120911a6ccdcac8bed9a72db7c8a087be1 and its remedy documents.
They are drawings, not runtime captures. Bracketed drawing notes describe
output omitted from the example.

01-first-open-and-search.txt       First open, Search and no ready agent
02-picker.txt                      Projects, invalid input, empty picker, no indexes
03-draft-turn-and-evidence.txt     Draft, running and idle keys, evidence, Actions
04-launch-and-index-status.txt    Browser launch, open, Send refusal, vector build

Controls shown

Enter         Run a typed slash command or preview typed prose. In an empty
              composer open the highlighted Search passage when available.
              In Actions stage the selected command. In the picker open the
              selected project or submit a typed project number.
F1            Open the Workbench Actions palette.
F2            Submit a typed command or reviewed confirmation. In the picker
              submit a number, next or refresh. A pasted line cannot submit a command.
F4            In the empty picker, open Add a folder with the current folder
              prefilled. Its browser command is on screen 06.
F5            Review the draft and its outgoing context.
F6            Open Send confirmation after Preview.
F8            Request Stop for the active turn.
F10, Ctrl+Q   Exit the terminal Workbench.
Ctrl+C        Stop a running turn. When idle, press again within two seconds
              to exit. In the browser helper, stop the helper.
Up/Down       Move the highlighted project, result or command.
Esc           Return from All commands or close Actions.
PgUp/PgDn     Scroll the current screen.
SEND <n>      Confirm the current reviewed Send. A pasted line cannot confirm.

Picker entry and slash commands

<number>                 Select a numbered project in the current catalog page.
next                     Load the next catalog page.
refresh                  Read the project catalog from its first page.
 /search <query>         Search selected indexes.
 /excerpt <number>       Open the numbered result's indexed passage.
 /find <query>           Find indexed code definitions or uses.
 /evidence add <number>  Attach the result's excerpt to the local draft.
 /evidence trim <number> | <text>
                          Keep the unique occurrence of text in the excerpt.
 /evidence trim <number> <start> <end>
                          Keep a UTF-8 byte range from the original excerpt.
 /evidence remove <number>
                          Remove an item from active evidence and keep it for Restore.
 /evidence forget         Discard removed items.
 /preview                Prepare the outgoing message and attached evidence for review.
 /send                   Open a fresh confirmation for a reviewed packet.
 /clients                Read installed-agent capabilities and readiness reasons.
 /mode                   Read the selected agent permission and available choices.
 /records                Browse saved Workbench records.
 /record <number>        Open a numbered record from that list.
 /help [question]        Search the bundled release guides.
 /help-chat <question>   Prepare a read-only agent turn bounded to release Help.
 /feedback               Review a public issue before any posting.
 /draft <prompt> | show  Set or inspect the local draft prompt.
 /context on|off|list    Enable, disable or list outgoing project context.
 /context budget <bytes> Set the draft attachment byte limit.
 /context add <evidence JSON>
                          Add qualified evidence to the draft.
 /context pin|unpin|remove|restore|original <id>
                          Modify evidence inclusion or restore its original excerpt.
 /context trim <id> <start-byte> <end-byte> | edit <id> <text>
                          Trim or edit an evidence excerpt in the local draft.
 /history list|add <entry JSON>|keep <number>|exclude <number>|undo <number>
                          Inspect or edit selected conversation history.
 /skill list|show|select <name>|base on|off|set <skill JSON>|clear
                          Inspect or edit the local skill selection and base prompt.

Shell commands and flags

airk workbench                            Start the terminal Workbench.
airk workbench --web [--project <id>]     Open browser Workbench and keep its helper alive.
airk workbench send --preview-file <file> Refuse Send outside a live terminal owner.
airk service start                        Start the AIRK service.
airk service status                       Read service health and identity.
airk open [--page index-library]          Open the Indexes and sources browser bookmark.
airk open --page index-library --for-folder <folder>
                                          Open Add a folder prefilled for folder.
airk open --project <id> --page index-library
                                          Open Indexes and sources for that project.
airk admin url                            Print the default Management bookmark.
airk library setup --root <folder> --apply
                                          Apply project and indexing setup for folder.
airk workbench --index <id>               Open Workbench with the specified read index.
airk index status                         Read the selected index status.
