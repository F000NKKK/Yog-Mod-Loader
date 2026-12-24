#!/usr/bin/env python3
"""Verify approved ICO frames and resource-only COFF objects, optionally PE binaries."""
import argparse
from pathlib import Path
import struct

RUST = Path(__file__).resolve().parents[1]
ASSETS = [
    ("yog", RUST / "crates/yog-cli/icons/yog-cli"),
    ("yog-script-generator", RUST / "crates/yog-script-generator/icons/yog-script-generator"),
    ("yog-script-compiler", RUST / "crates/yog-script-compiler/icons/yog-script-compiler"),
    ("yog-script-analyzer", RUST / "crates/yog-script-analyzer/icons/yog-analyzer"),
]
MACHINES = {"x86": 0x14C, "x86_64": 0x8664, "aarch64": 0xAA64}

def frames(path):
    data = path.read_bytes()
    reserved, kind, count = struct.unpack_from("<HHH", data)
    assert (reserved,kind,count) == (0,1,7), path
    result=[]
    for i in range(count):
        off=6+16*i
        w,h,_,_,planes,bits,size,start=struct.unpack_from("<BBBBHHII",data,off)
        assert start+size<=len(data)
        result.append((w or 256,h or 256,data[start:start+size]))
    assert len({(w,h) for w,h,_ in result}) == 7
    return result

def sections(data, offset):
    machine,count,_,_,_,optional,_=struct.unpack_from("<HHIIIHH",data,offset)
    found={}
    for i in range(count):
        off=offset+20+optional+40*i
        name=data[off:off+8].split(b"\0",1)[0].decode("ascii")
        _,_,size,pointer=struct.unpack_from("<IIII",data,off+8)
        found[name]=data[pointer:pointer+size]
    return machine,found

def validate(data, assets):
    for w,h,frame in assets:
        assert frame in data, f"missing exact {w}x{h} icon frame"

def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("--pe-dir",type=Path)
    args=parser.parse_args()
    for binary,asset in ASSETS:
        images=frames(asset.with_suffix(".ico"))
        for arch,machine in MACHINES.items():
            coff=Path(f"{asset}.{arch}.coff").read_bytes()
            actual,table=sections(coff,0)
            assert actual == machine
            assert set(table)=={".rsrc$01",".rsrc$02"}, table.keys()
            validate(table[".rsrc$02"],images)
        if args.pe_dir:
            exe=(args.pe_dir/f"{binary}.exe").read_bytes()
            assert exe[:2]==b"MZ"
            off=struct.unpack_from("<I",exe,0x3c)[0]
            assert exe[off:off+4]==b"PE\0\0"
            _,table=sections(exe,off+4)
            assert ".rsrc" in table,binary
            validate(table[".rsrc"],images)
        print(f"{binary}: seven approved frames, all three resource objects")
if __name__=="__main__":
    main()
