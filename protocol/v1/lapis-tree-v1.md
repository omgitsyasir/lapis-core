# lapis-tree-v1

The content hash of a game install folder. Two folders with the same base game files have the
same root, on any operating system, whether or not an overlay is applied.

## Root

The root is the BLAKE3 hash (32 bytes, written as 64 lowercase hex digits) of this byte stream:

1. The 14 bytes `lapis-tree-v1\n` (`\n` is the single byte 0x0A).
2. For each file, one line: `file` TAB `{size}` TAB `{blake3}` TAB `{path}` LF.
   - TAB is 0x09, LF is 0x0A. There is nothing else between or around the fields.
   - `size`: the length in bytes, in decimal, no leading zeros (`0` for an empty file).
   - `blake3`: BLAKE3 of the file's contents, 64 lowercase hex digits.
   - `path`: relative to the root, `/`-separated, UTF-8, no leading `/` or `./`.

Lines are ordered by the bytes of `path` (unsigned, byte by byte, a prefix first). This is Go's
`sort.Strings` order. It is not a locale or case-insensitive order, and it is not the order of a
directory-by-directory walk: `a-b` < `a.txt` < `a/z`.

Folders have no line, so empty folders don't change the root. File modes, owners and timestamps
are ignored. Names are used as the filesystem gives them: **no Unicode normalization**.

Read file contents as a stream; files can be many gigabytes.

## String forms

| Form | Use |
| :--- | :--- |
| `tree:blake3:{hex}` | the hash of a tree (also how JSON stores it) |
| `lapis-tree-v1:{hex}` | the same tree used as a game's canonical id |

## Exclusions

These entries **directly in the root** are skipped, compared ASCII case-insensitively, and never
traversed. The same names deeper in the tree are ordinary files or folders.

- `.lapis-vanilla` (folder)
- `.lancommander` (folder)
- `lapis_tree.json` (file)

The root itself may be a link to a folder.

## Errors

A hasher must fail, naming the path, and never return a root when it finds:

- the root missing or not a folder;
- a symbolic link or junction, or anything that is neither a regular file nor a folder;
- a name that is not valid UTF-8;
- a name containing a control character (Unicode category Cc) or a backslash;
- two entries (files or folders) whose relative paths are equal after lowercasing. "Lowercase"
  is the full Unicode mapping, including the Greek final-sigma rule (in Go,
  `golang.org/x/text/cases.Lower(language.Und)`, not `strings.ToLower`);
- `.lapis-vanilla/journal.json`: an overlay change was interrupted and must be recovered first;
- an overlay manifest that can't be read or is invalid (below).

Excluded entries are not checked.

## Overlays

An overlay is a set of files (for example an emulator) written over the base install. Each is
described by `.lapis-vanilla/overlay-{provider}.json`, and the originals it replaced are kept at
`.lapis-vanilla/files/{path}`. The root describes the **base install**, so read every
`overlay-*.json` and then, after listing the files on disk (the error checks above apply to that
listing):

- for every record, drop any file on disk whose lowercased path equals the record's lowercased
  `path`;
- if the record has `replaced: true`, add an entry with the record's `path`, `originalSize` and
  `originalBlake3`. Do this even if the file is now different or gone.

A file an overlay added therefore has no line, and a file it replaced is entered as it was.

### Manifest fields

```json
{
  "schema": 1,
  "provider": "gbe",
  "version": "1.0",
  "appliedAt": "2026-01-01T00:00:00Z",
  "files": [
    {
      "path": "bin/game.exe",
      "replaced": true,
      "size": 6,
      "blake3": "<64 hex: what the overlay wrote>",
      "originalSize": 2,
      "originalBlake3": "<64 hex: what was there before>"
    }
  ]
}
```

| Field | Meaning |
| :--- | :--- |
| `schema` | always `1` |
| `provider` | `[a-z0-9._-]+`, equal to the `{provider}` in the file name |
| `version` | string or `null` |
| `appliedAt` | RFC 3339 time; `appliedOn` is accepted when reading |
| `path` | relative, `/`-separated |
| `replaced` | whether an original existed |
| `size`, `blake3` | the file the overlay wrote |
| `originalSize`, `originalBlake3` | the replaced file; required when `replaced` is true, else `null` |

A manifest is invalid if a field breaks the table, if a lowercased path is listed twice across
all manifests, or if a path is unsafe: absolute; with an empty, `.` or `..` segment; containing
`\`, `:` or a control character; with a segment ending in a dot or space, or whose part before
the first dot is a Windows device name (`CON`, `PRN`, `AUX`, `NUL`, `COM1`-`COM9`,
`LPT1`-`LPT9`); or starting in one of the excluded root entries.

## Golden vector

A folder with these seven files:

| Path | Contents (bytes) |
| :--- | :--- |
| `B.txt` | `upper\n` |
| `a-b` | `dash\n` |
| `a.txt` | `hello\n` |
| `a/z` | `nested\n` |
| `bin/game.exe` | `MZ` |
| `data/ünïcode.txt` | `x` (the name uses precomposed U+00FC and U+00EF) |
| `empty` | (none) |

The full hash stream, 576 bytes (the gaps are single TAB bytes, every line ends in one LF):

```text
lapis-tree-v1
file	6	8f668586f11d1237890bb7d5d14c7b59bd772c5e768d443c87eaf1f51ff01c35	B.txt
file	5	65e9cb00eea1b5da33ac453b1e770a1ab10a486803fef1e27b37adc33fd6acf9	a-b
file	6	8e4c7c1b99dbfd50e7a95185fead5ee1448fa904a2fdd778eaf5f2dbfd629a99	a.txt
file	7	98081ad05231339f7150ccb360357f9d6c9e16d53d2c5fa8c61f4c72a51de8f2	a/z
file	2	97de7c243e7f9be698746b13528370b9e729957d90f7eb6ce2ef3fea6bbb00ea	bin/game.exe
file	1	3ae7d805f6789a6402acb70ad4096a85a56bf6804eaf25c0493ac697548d30b5	data/ünïcode.txt
file	0	af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262	empty
```

Root: `a4fd4c39fd101b3daa5c1f89cb49f8117f3ebac3d0d6894ef7361157c17e035b`

An empty folder (the header alone):
`439d45001ff7151d92d79b5f8bf18062d75285b1b6461f47a8239bc98dab3af6`

### Variant: excluded files and an overlay

Start from the seven files above, then:

- add `.lancommander/manifest.yml` (`x`), `LAPIS_TREE.json` (`{}`) and `.lapis-vanilla/notes`
  (`x`);
- apply an overlay: `bin/game.exe` becomes `other`, keeping the original `MZ` at
  `.lapis-vanilla/files/bin/game.exe`, and a new file `steam_api.dll` (`emu`) is added, with
  both recorded in `.lapis-vanilla/overlay-gbe.json`.

The root is the same `a4fd4c39...035b`.
