#![cfg(target_os = "linux")]

use gilt::baseline::hash;
use serde_json::json;
use std::{fs, path::Path, process::Command};

fn install_png(root: &Path) -> String {
    let package = root.join("png");
    fs::create_dir_all(package.join("src")).unwrap();
    for file in ["src/image.gilt", "adapter.c", "gilt.json"] {
        fs::copy(Path::new("packages/png").join(file), package.join(file)).unwrap();
    }
    let library = "libpng16.so.16";
    let path = Command::new("gcc")
        .arg(format!("-print-file-name={library}"))
        .output()
        .unwrap();
    fs::copy(
        String::from_utf8(path.stdout).unwrap().trim(),
        package.join(library),
    )
    .unwrap();
    let manifest = package.join("gilt.json");
    let mut fixture: serde_json::Value =
        serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    fixture["native"]["library_sha256"] = json!(hash(fs::read(package.join(library)).unwrap()));
    fs::write(&manifest, fixture.to_string()).unwrap();
    hash(fs::read(manifest).unwrap())
}

fn consumer(root: &Path) {
    let pin = install_png(root);
    fs::write(
        root.join("gilt.json"),
        json!({
            "edition":1,"sources":["main.gilt"],
            "dependencies":[{"name":"png","path":"png"}],"trusted_native":{"png":pin}
        })
        .to_string(),
    )
    .unwrap();
    fs::write(
        root.join("main.gilt"),
        r#"program {
        import png.image.decode;
        import png.image.block;
        import std.v1.stream;
        budget(67108864);
        buffer pixels[arg(2),arg(2)] {
            let width=0; let height=0; let status=0;
            let attempt=0;
            while attempt < 2 {
                decode(pixels,width,height,status);
                assert(status==arg(3));
                attempt=attempt+1;
            }
            bytes meta[5];
            meta[0]=status;
            meta[1]=width/256; meta[2]=width%256;
            meta[3]=height/256; meta[4]=height%256;
            let head=stream.write(meta,0,5);
            assert(head.ok);
            bytes rgba[65536];
            let pos=0; let size=0;
            while pos < width*height*4 {
                block(pixels,width,height,pos,rgba,size);
                assert(size>0);
                let part=stream.write(rgba,0,size);
                assert(part.ok);
                pos=pos+size;
            }
        } else { assert(0); }
    }"#,
    )
    .unwrap();
    build(root);
}

fn build(root: &Path) {
    let build = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(root)
        .args(["runtime", "main.gilt", "--out", "build"])
        .output()
        .unwrap();
    assert!(build.status.success(), "{build:?}");
}

#[test]
#[ignore = "requires libpng16 development files and Python 3.9+"]
fn pixelflut_client() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let example = Path::new("examples/pixelflut-native");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(example.join("gilt.json")).unwrap()).unwrap();
    assert_eq!(
        manifest["trusted_native"]["png"],
        hash(fs::read("packages/png/gilt.json").unwrap())
    );
    manifest["trusted_native"]["png"] = json!(install_png(root));
    fs::write(root.join("gilt.json"), manifest.to_string()).unwrap();
    fs::copy(example.join("main.gilt"), root.join("main.gilt")).unwrap();
    fs::create_dir_all(root.join("pixelflut/src")).unwrap();
    for file in ["gilt.json", "src/frame.gilt"] {
        fs::copy(
            format!("packages/pixelflut/{file}"),
            root.join("pixelflut").join(file),
        )
        .unwrap();
    }
    build(root);
    let run = Command::new("python3")
        .current_dir(root)
        .args([
            "-I",
            "-c",
            concat!(
                include_str!("png_fixture.py"),
                "\n",
                include_str!("pixelflut_client.py")
            ),
        ])
        .status()
        .unwrap();
    assert!(run.success());
}

#[test]
fn ordinary_program_needs_no_png_library() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("plain.gilt"), "program { print(42); }").unwrap();
    let build = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(temp.path())
        .args(["runtime", "plain.gilt", "--out", "plain"])
        .output()
        .unwrap();
    assert!(build.status.success(), "{build:?}");
    let deps = Command::new("readelf")
        .current_dir(temp.path())
        .args(["-d", "plain/program"])
        .output()
        .unwrap();
    assert!(deps.status.success());
    assert!(!String::from_utf8(deps.stdout).unwrap().contains("libpng"));
}

#[test]
#[ignore = "requires libpng16 development files and Python 3.9+"]
fn straight_pixels() {
    let temp = tempfile::tempdir().unwrap();
    consumer(temp.path());
    let cases = concat!(
        include_str!("png_fixture.py"),
        r#"
import random, subprocess

def decode(data, capacity=67108864, status=0):
    with open('input', 'wb') as file:
        file.write(data)
    return subprocess.check_output(['build/program', 'input', str(capacity), str(status)])

assert decode(png(1,2,8,6,bytes.fromhex('00 12ab0300 00 808182fe'))) == bytes.fromhex('00 0001 0002 12ab0300 808182fe')
gamma = chunk(b'gAMA', struct.pack('>I', 100000))
assert decode(png(1,1,8,2,b'\0\x12\xab\x03',gamma)) == bytes.fromhex('00 0001 0001 12ab03ff')
assert decode(png(4,1,2,0,b'\0\x1b')) == bytes.fromhex('00 0004 0001 000000ff 555555ff aaaaaaff ffffffff')
assert decode(png(2,1,8,4,b'\0\x23\x01\x98\xfe')) == bytes.fromhex('00 0002 0001 23232301 989898fe')
palette = chunk(b'PLTE', bytes.fromhex('12ab03 210102 102030')) + chunk(b'tRNS', b'\0\x7f')
assert decode(png(3,1,2,3,b'\0\x18',palette)) == bytes.fromhex('00 0003 0001 12ab0300 2101027f 102030ff')
key = chunk(b'tRNS', bytes.fromhex('0012 00ab 0003'))
assert decode(png(1,1,8,2,b'\0\x12\xab\x03',key)) == bytes.fromhex('00 0001 0001 12ab0300')
assert decode(png(1,1,1,0,b'\0\x80',chunk(b'vpAg',b'abc'))) == bytes.fromhex('00 0001 0001 ffffffff')
pixels = random.Random(7).randbytes(257*80*4)
rows = b''.join(b'\0'+pixels[i:i+1028] for i in range(0,len(pixels),1028))
large = png(257,80,8,6,rows)
assert decode(large) == bytes.fromhex('00 0101 0050') + pixels

def reject(data, status=1, capacity=67108864):
    assert decode(data, capacity, status) == bytes([status,0,0,0,0])

def corrupt(data):
    return data[:-1] + bytes([data[-1]^1])

red = chunk(b'PLTE', bytes.fromhex('ff0000'))
assert decode(png(1,1,8,3,b'\0\0',red)) == bytes.fromhex('00 0001 0001 ff0000ff')
reject(png(1,1,8,3,b'\0\x01',red))
reject(png(1,1,8,3,b'\0\xff',red))
reject(png(1,1,2,3,b'\0\xc0',palette))
reject(large, 3, len(pixels)-1)
reject(large[:-12])
reject(large[:-21])
reject(corrupt(large))
reject(corrupt(large[:-12])+large[-12:])
reject(large[:33]+chunk(b'IDAT',corrupt(zlib.compress(rows)))+large[-12:])
reject(large[:-12]+corrupt(chunk(b'tEXt',b'key\0value'))+large[-12:])
reject(large+b'junk')
reject(b'')
reject(png(1,1,16,0,b'\0\0\0'),2)
reject(png(1,1,8,0,b'\0\0',interlace=1),2)
reject(png(1,1,8,0,b'\0\0',chunk(b'acTL',struct.pack('>II',1,0))),2)
reject(png(16385,1,8,0,b''),3)
reject(png(1,16385,8,0,b''),3)
reject(png(0x7fffffff,1,8,0,b''),3)
reject(png(4096,4097,1,0,b''),3)
reject(png(1,1,8,0,b'\0\0',chunk(b'tEXt',b'key\0'+bytes(4<<20))),3)
reject(bytes((32<<20)+1),3)
"#
    );
    let run = Command::new("python3")
        .current_dir(temp.path())
        .args(["-I", "-c", cases])
        .status()
        .unwrap();
    assert!(run.success());
}
