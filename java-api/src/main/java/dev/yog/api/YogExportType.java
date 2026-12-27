package dev.yog.api;

import dev.yog.data.YogFrame;

/** A compiler-described type in a native export's packed frame. */
public interface YogExportType {
    void pack(YogFrame.Packer out, Object value);
    Object unpack(YogFrame.Unpacker in);
}
