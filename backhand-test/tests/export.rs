//! NFS export table written by [`FilesystemWriter`]

#![cfg(all(feature = "xz", feature = "__test_unsquashfs"))]

use std::io::Cursor;
use std::process::Command;

use backhand::v4::reader::SquashFsReader;
use backhand::v4::squashfs::Squashfs;
use backhand::{Export, FilesystemReader, FilesystemWriter};

/// Check that the export table has the position of every inode, in the order of inode numbers
fn check_export_table(image: &[u8]) {
    let mut squashfs = Squashfs::from_reader(Cursor::new(image.to_vec())).unwrap();
    let superblock = squashfs.superblock;
    assert!(superblock.nfs_export_table_exists());

    let (blocks, inodes) = squashfs
        .file
        .uncompress_metadatas(
            superblock.inode_table,
            &superblock,
            superblock.dir_table,
            &squashfs.kind,
        )
        .unwrap();
    let size = u64::from(superblock.inode_count) * 8;
    let (_, export) = squashfs
        .file
        .lookup_table::<Export>(&superblock, superblock.export_table, size, &squashfs.kind)
        .unwrap();

    assert_eq!(export.len(), superblock.inode_count as usize);
    for (number, export) in (1u32..).zip(&export) {
        let inode = (blocks[&(export.num >> 16)] + (export.num & 0xffff)) as usize;
        // the inode number is the last field of the inode header
        assert_eq!(inodes[inode + 12..inode + 16], number.to_le_bytes(), "inode {number}");
    }
}

#[test]
fn test_export_table() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    std::fs::create_dir_all(src.join("dir")).unwrap();
    std::fs::write(src.join("a"), b"linked").unwrap();
    std::fs::hard_link(src.join("a"), src.join("dir/b")).unwrap();
    // more than one metadata block of inodes, and of export table entries
    for i in 0..1500 {
        std::fs::write(src.join(format!("dir/{i}")), i.to_string()).unwrap();
    }

    let image = tmp.path().join("image.squashfs");
    let output = Command::new("mksquashfs")
        .arg(&src)
        .arg(&image)
        .args(["-comp", "xz", "-noappend", "-no-xattrs", "-quiet"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let image = std::fs::read(&image).unwrap();
    check_export_table(&image);

    let reader = FilesystemReader::from_reader(Cursor::new(image)).unwrap();
    let mut written = Cursor::new(vec![]);
    FilesystemWriter::from_fs_reader(&reader).unwrap().write(&mut written).unwrap();
    check_export_table(written.get_ref());
}
