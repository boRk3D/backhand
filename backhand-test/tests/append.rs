//! Images written by [`FilesystemWriter::write_appended`]

#![cfg(all(unix, feature = "xz", feature = "__test_unsquashfs"))]

use std::io::Cursor;
use std::os::unix::fs::MetadataExt;
use std::process::Command;

use backhand::{FilesystemReader, FilesystemWriter, NodeHeader, SuperBlock};

fn run(command: &mut Command) {
    let output = command.output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}

/// The data of the original image stays in place, and unsquashfs reads old and new files
#[test]
fn test_write_appended() {
    // with the second argument, the end of a large file is stored in a fragment
    for fragments in ["-no-progress", "-always-use-fragments"] {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("src");
        std::fs::create_dir_all(&src).unwrap();
        let large: Vec<u8> = (0..100_000u32).flat_map(u32::to_le_bytes).collect();
        let mut sparse = vec![0; 1 << 20];
        sparse.extend(b"end");
        let mut files = vec![
            ("empty", vec![]),
            ("small", b"small".to_vec()),
            ("large", large.clone()),
            ("sparse", sparse),
            ("replaced_small", b"old".to_vec()),
            ("replaced_large", vec![1; 300_000]),
        ];
        for (name, data) in &files {
            std::fs::write(src.join(name), data).unwrap();
        }
        std::fs::hard_link(src.join("large"), src.join("link")).unwrap();

        let image = tmp.path().join("image.squashfs");
        run(Command::new("mksquashfs").arg(&src).arg(&image).args([
            "-comp",
            "xz",
            "-noappend",
            "-no-xattrs",
            "-quiet",
            fragments,
        ]));
        let image = std::fs::read(&image).unwrap();

        let reader = FilesystemReader::from_reader(Cursor::new(image.clone())).unwrap();
        let mut writer = FilesystemWriter::from_fs_reader(&reader).unwrap();
        files[4].1 = vec![2; 300_000];
        files[5].1 = b"new".to_vec();
        for (name, data) in &files[4..] {
            writer.replace_file(name, Cursor::new(data.clone())).unwrap();
        }
        let header = NodeHeader::new(0o644, 0, 0, 0);
        writer.push_file(Cursor::new(b"added"), "added", header).unwrap();
        files.push(("added", b"added".to_vec()));
        files.push(("link", large));
        let mut written = Cursor::new(vec![]);
        writer.write_appended(&mut written, &reader).unwrap();
        let written = written.into_inner();

        // the superblock has the position of the inode table, where the data ends
        let data_end = u64::from_le_bytes(image[64..72].try_into().unwrap()) as usize;
        assert!(written[SuperBlock::SIZE..data_end] == image[SuperBlock::SIZE..data_end]);

        let written_path = tmp.path().join("written.squashfs");
        std::fs::write(&written_path, &written).unwrap();
        let out = tmp.path().join("out");
        run(Command::new("unsquashfs").args(["-no-xattrs", "-d"]).arg(&out).arg(&written_path));
        assert_eq!(std::fs::read_dir(&out).unwrap().count(), files.len());
        for (name, data) in &files {
            assert!(std::fs::read(out.join(name)).unwrap() == *data, "{name}");
        }
        let inode = |name: &str| std::fs::metadata(out.join(name)).unwrap().ino();
        assert_eq!(inode("large"), inode("link"));
    }
}
