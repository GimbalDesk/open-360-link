//! Drive a portable installation with disposable, signed downloads and a
//! simulated OS launch. The real extraction, file checks and swaps run here.
use super::{portable, tests::future, INSTALLED};
use base64::{engine::general_purpose::STANDARD, Engine};
use ed25519_dalek::{Signer, SigningKey};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{Cursor, Write},
    path::Path,
};

fn package(suffix: &str, version: &str) -> BTreeMap<String, Vec<u8>> {
    let ext = if suffix.ends_with(".zip") { ".exe" } else { "" };
    let mut files = BTreeMap::new();
    for tool in ["gui", "ctl", "server"] {
        files.insert(
            format!("open-360-link-{tool}{ext}"),
            format!("{tool} {version}").into_bytes(),
        );
    }
    files.insert("install-source".into(), b"standalone\n".to_vec());
    files.insert(
        "docs/images/example.webp".into(),
        version.as_bytes().to_vec(),
    );
    let hashes: BTreeMap<_, _> = files
        .iter()
        .map(|(k, v)| (k, format!("{:x}", Sha256::digest(v))))
        .collect();
    let data = serde_json::json!({"version":version,"platform":suffix,"files":hashes});
    files.insert(
        "install-manifest.json".into(),
        serde_json::to_vec(&data).unwrap(),
    );
    files
}

fn archive(suffix: &str, tag: &str, files: &BTreeMap<String, Vec<u8>>) -> Vec<u8> {
    let platform = suffix.split('.').next().unwrap();
    let dir = format!("open-360-link-{tag}-{platform}");
    if suffix.ends_with(".zip") {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, data) in files {
            zip.start_file(
                format!("{dir}/{name}"),
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap().into_inner()
    } else {
        let encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        let mut tar = tar::Builder::new(encoder);
        for (name, data) in files {
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            tar.append_data(&mut header, format!("{dir}/{name}"), data.as_slice())
                .unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap()
    }
}

fn feed(key: &SigningKey, tag: &str, suffix: &str, data: &[u8]) -> Vec<u8> {
    let digest = Sha256::digest(data);
    let message = format!(
        "Open 360 Link portable update v1\n{tag}\n{digest:x}  open-360-link-{tag}-{suffix}\n"
    );
    let signature = STANDARD.encode(key.sign(message.as_bytes()).to_bytes());
    serde_json::to_vec(&serde_json::json!({"message":message, "signature":signature})).unwrap()
}

fn check(root: &Path, files: &BTreeMap<String, Vec<u8>>) {
    for (name, bytes) in files {
        assert_eq!(&fs::read(root.join(name)).unwrap(), bytes);
    }
}

pub(super) fn write_package(root: &Path, suffix: &str) {
    fs::create_dir_all(root.join("docs/images")).unwrap();
    for (name, data) in package(suffix, INSTALLED) {
        fs::write(root.join(name), data).unwrap();
    }
}

#[test]
fn signed_portable_update_replaces_the_whole_package_and_recovers_on_failed_launch() {
    let key = SigningKey::from_bytes(&[19; 32]);
    let public = STANDARD.encode(key.verifying_key().as_bytes());
    let tag = future(7);
    for suffix in [
        "windows-x86_64.zip",
        "linux-x86_64.tar.gz",
        "linux-arm64.tar.gz",
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let parent = tmp.path().canonicalize().unwrap();
        let root = parent.join("My Open 360 Link");
        let old = package(suffix, INSTALLED);
        write_package(&root, suffix);
        let new = package(suffix, &tag[1..]);
        let archive = archive(suffix, &tag, &new);
        let signed = feed(&key, &tag, suffix, &archive);
        let apply = |metadata: &[u8], data: &[u8], launch: bool| {
            portable::install(
                &root,
                suffix,
                &tag,
                &public,
                |url, limit| {
                    let feed_url = format!(
                        "https://gimbaldesk.github.io/open-360-link/updates/{tag}/portable.json"
                    );
                    let bytes = if url == feed_url {
                        metadata
                    } else {
                        let name = format!("open-360-link-{tag}-{suffix}");
                        assert_eq!(url, format!("https://github.com/GimbalDesk/open-360-link/releases/download/{tag}/{name}"));
                        data
                    };
                    assert!(bytes.len() as u64 <= limit);
                    Ok(bytes.to_vec())
                },
                |exe| {
                    assert_eq!(
                        fs::read_to_string(exe).unwrap(),
                        format!("gui {}", &tag[1..])
                    );
                    check(&root, &new);
                    launch
                },
            )
        };
        let other = SigningKey::from_bytes(&[23; 32]);
        for bad in [
            feed(&other, &tag, suffix, &archive),
            feed(&key, &future(8), suffix, &archive),
            feed(&key, &tag, "wrong-platform", &archive),
        ] {
            assert_eq!(apply(&bad, &archive, true), Err("signature"));
        }
        assert_eq!(apply(&signed, b"damaged", true), Err("signature"));
        let existing = parent.join(format!("My Open 360 Link.previous-v{INSTALLED}"));
        fs::write(&existing, b"existing backup").unwrap();
        assert_eq!(apply(&signed, &archive, true), Err("backup"));
        assert_eq!(fs::read(&existing).unwrap(), b"existing backup");
        fs::remove_file(existing).unwrap();
        let personal = root.join("docs/recording.mp4");
        fs::write(&personal, b"mine").unwrap();
        assert_eq!(apply(&signed, &archive, true), Err("layout"));
        assert_eq!(fs::read(&personal).unwrap(), b"mine");
        fs::remove_file(personal).unwrap();
        assert_eq!(apply(&signed, &archive, false), Err("probe"));
        check(&root, &old);
        assert_eq!(fs::read_dir(&parent).unwrap().count(), 1);
        let primary =
            format!("https://gimbaldesk.github.io/open-360-link/updates/{tag}/portable.json");
        let mirror =
            "https://raw.githubusercontent.com/GimbalDesk/open-360-link/update-feeds/portable.json";
        let asset = format!("https://github.com/GimbalDesk/open-360-link/releases/download/{tag}/open-360-link-{tag}-{suffix}");
        let mut requests = Vec::new();
        if suffix.ends_with(".zip") {
            let failed = portable::install(
                &root,
                suffix,
                &tag,
                &public,
                |url, _| {
                    requests.push(url.to_owned());
                    Err("limited")
                },
                |_| panic!("failed feeds must not start a package"),
            );
            assert_eq!(failed, Err("limited"));
            assert_eq!(requests, [primary.as_str(), mirror]);
            check(&root, &old);
            requests.clear();
        }
        let previous = portable::install(
            &root,
            suffix,
            &tag,
            &public,
            |url, _| {
                requests.push(url.to_owned());
                if url == primary {
                    Err("network")
                } else if url == mirror {
                    Ok(signed.clone())
                } else {
                    Ok(archive.clone())
                }
            },
            |exe| exe.is_file(),
        )
        .unwrap();
        assert_eq!(requests, [primary.as_str(), mirror, asset.as_str()]);
        check(&previous, &old);
        check(&root, &new);
        assert_eq!(fs::read_dir(&parent).unwrap().count(), 2);
    }
}

#[test]
fn signed_archive_cannot_escape_the_package_or_overwrite_user_changes() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap();
    let root = dir.join("portable");
    let suffix = "windows-x86_64.zip";
    let key = SigningKey::from_bytes(&[11; 32]);
    let public = STANDARD.encode(key.verifying_key().as_bytes());
    let tag = future(5);
    write_package(&root, suffix);
    let mut files = package(suffix, &tag[1..]);
    files.insert("../../../outside.txt".into(), b"outside".to_vec());
    let data = archive(suffix, &tag, &files);
    let signed = feed(&key, &tag, suffix, &data);
    let install = || {
        portable::install(
            &root,
            suffix,
            &tag,
            &public,
            |url, _| {
                Ok(if url.ends_with(".json") {
                    signed.clone()
                } else {
                    data.clone()
                })
            },
            |_| panic!("unexpected launch"),
        )
    };
    assert_eq!(install(), Err("archive"));
    assert!(!dir.join("outside.txt").exists());
    let edited = root.join("docs/images/example.webp");
    fs::write(&edited, b"my file").unwrap();
    assert_eq!(install(), Err("layout"));
    assert_eq!(fs::read(edited).unwrap(), b"my file");
    #[cfg(unix)]
    {
        fs::remove_dir_all(root.join("docs")).unwrap();
        std::os::unix::fs::symlink(&dir, root.join("docs")).unwrap();
        assert_eq!(install(), Err("layout"));
    }
}
