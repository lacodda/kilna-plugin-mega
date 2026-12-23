<p align="center">
  <a href="https://github.com/lacodda/kilna-plugin-mega/actions"><img src="https://img.shields.io/github/actions/workflow/status/lacodda/kilna-plugin-mega/ci.yml?style=flat-square" alt="CI"></a>
  <a href="https://github.com/lacodda/kilna-plugin-mega/releases"><img src="https://img.shields.io/github/v/release/lacodda/kilna-plugin-mega?style=flat-square" alt="Release"></a>
  <a href="https://github.com/lacodda/kilna-plugin-mega/blob/main/LICENSE"><img src="https://img.shields.io/github/license/lacodda/kilna-plugin-mega?style=flat-square" alt="License"></a>
</p>

> Keeps a [kilna](https://github.com/lacodda/kilna) space's files in MEGA, through MEGAcmd: sent up, listed, read back and brought down, each one checked by its size.

kilna can keep a space's files in a cloud as well as on the disk, and free the disk of the ones you no longer work on. It talks to the cloud through a storage plugin. This plugin is kilna's way to MEGA: it does every transfer with [MEGAcmd](https://mega.io/cmd), under the session MEGAcmd is logged in with, so it never sees your password and keeps no state of its own.

## Install

1. Install MEGAcmd from [mega.io/cmd](https://mega.io/cmd) and log in once:

   ```sh
   mega-login you@example.com
   ```

2. Install the plugin.

   Windows (PowerShell):

   ```powershell
   irm https://raw.githubusercontent.com/lacodda/kilna-plugin-mega/main/tools/install.ps1 | iex
   ```

   macOS and Linux:

   ```sh
   curl -fsSL https://raw.githubusercontent.com/lacodda/kilna-plugin-mega/main/tools/install.sh | sh
   ```

The installer puts the plugin in kilna's `plugins` folder. It needs kilna v0.257 or later: its MEGAcmd folder is chosen in the system's dialog, a kind of setting an older kilna cannot read. Plugin v0.3.0 is the last for an older kilna. `KILNA_PLUGIN_MEGA_VERSION` pins a release, `KILNA_PLUGIN_MEGA_DIR` another folder.

## Using it

In kilna: **Settings → Files → Cloud**. Choose **MEGA** as the storage plugin and a folder in MEGA, such as `/kilna/My space`, and save the profile. A file goes to the same place under that folder as it has under the space's media folder, so the cloud reads like the disk without kilna.

From there, **Take what is there** marks every file MEGA already holds at the same size, sending nothing; **Send everything** sends what MEGA lacks, one file at a time; and a work's **Free space** sends its files and lets each one leave the disk only once MEGA lists it whole. A freed picture or video keeps a still in its place. A picture or a video that only MEGA holds is drawn by the thumbnail MEGA keeps of it, and opened, by its 1000 px preview - neither brings the file itself down. **Download** brings it back. A file MEGA holds that moves on the disk - renamed, carried into a folder, or with its work's folder - takes its copy in MEGA along, moved there without coming down (kilna v0.257).

## What it does with MEGA

| kilna asks | MEGAcmd does |
| --- | --- |
| `put` | `mkdir -p` the folder, then `put -c` the file into it, and waits until MEGA lists the file at its size |
| `get` | `get` the file to `.{name}.mega` beside its place - a name kilna never lists - then moves it into place whole |
| `list` | `ls -lR` the folder: every file and folder under it, with sizes |
| `stat` | `ls -l` the one path |
| `remove` | `mv` the file to MEGA's rubbish bin, from where it can still be brought back |
| `cancel` | `transfers -c` the transfer kilna stopped, and takes away what it wrote of a file brought back |
| `picture` | `thumbnail` (200 px, about 8 KB) or `preview` (up to 1000 px, about 70 KB) of the file, written beside its place and moved there whole; a file MEGA keeps no picture of - a sound, a text - is answered with none, not with a failure |
| `move` | `mkdir -p` the folder the file goes to, then `mv` the file there inside MEGA - no byte comes down; never onto a file already there |
| `prune` | `ls` the folder and, when it holds nothing, `mv` it to the rubbish bin; then the one over it, up to the space's own folder (kilna v1.25) |

The plugin answers with what MEGA lists, never with what a command said it did, and kilna checks the size on its own: a file leaves the disk only once the cloud holds it whole. Progress is drawn from MEGAcmd's own bars.

MEGA keeps a picture of a file when the client that sent it made one: MEGAsync and MEGAcmd do for pictures, and for videos where they can read them.

MEGAcmd's server answers only a few clients at once, and with more it turns some away - transfers among them. So the plugin runs at most two MEGAcmd calls at a time, whichever copy of it runs them, and a call turned away is made again, a little later each time.

MEGAcmd moves files in a server of its own, which goes on once the client that asked is gone. So a transfer kilna stops is called off there with `cancel`, and every `put` and `get` first calls off what a stopped one left of the same file - after kilna itself was closed mid-transfer, say - so a stop never ends in a file arriving later.

## Settings

In kilna: **Settings → Plugins**.

| Key | Default | Meaning |
| --- | --- | --- |
| `megacmd` | empty | The folder MEGAcmd is installed in, chosen with **Choose…** or written by hand. Empty looks where its installer puts it: `%LOCALAPPDATA%\MEGAcmd` or `%ProgramFiles%\MEGAcmd` on Windows, `/Applications/MEGAcmd.app/Contents/MacOS` on macOS, the `PATH` on Linux. |

## Status

The plugin is checked against a real MEGA account on Windows: names in any script, a file named otherwise on the disk, a file brought back over an old one, a path that is not there, a transfer stopped half way, the pictures of a picture and of a video, and a sound that has none. On macOS and Linux it is built and tested, and calls MEGAcmd the same way through `mega-exec`, but has not been run against a real account.

## The protocol

A kilna plugin is an executable run once per call: `--manifest` prints what it offers, `run` reads one invocation on stdin and prints one outcome on stdout. A storage plugin names its service in the manifest - `"storage": { "service": "MEGA", "offers": ["picture", "move", "prune"] }` - and offers no buttons; kilna asks it `put`, `get`, `list`, `stat`, `remove` and `cancel` with `"target": "storage"`, and reads `entries` back. `offers` names the commands it answers beyond those: `picture` is asked with `remote`, `size` (`thumb` or `preview`) and `local`, and answers with the picture written in `files` - or with no file when there is none; `move` is asked with `from` and `to`, and answers with the entry at `to`; `prune` is asked with `remote` and `above`, and answers with the folders that went. See [Writing a plugin](https://lacodda.github.io/kilna/guides/writing-a-plugin/).

## License

MIT
