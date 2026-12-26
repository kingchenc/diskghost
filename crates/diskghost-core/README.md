# diskghost-core

The engine behind [Diskghost](https://github.com/kingchenc/diskghost), as a
library: a parallel scan of a folder or a whole drive, the biggest folders and
files in it, a search by name, byte-identical duplicates, snapshots of a scan and
what changed between two of them. On Windows it can read a drive from the NTFS
file table, which needs administrator rights.

```rust
let report = diskghost_core::scan(".".as_ref(), 10);
println!("{} bytes in {} files", report.total_size, report.total_files);
```

It is made for the two programs and changes with them. For those, install
`diskghost` (command line) or `diskghost-gui` (desktop app).
