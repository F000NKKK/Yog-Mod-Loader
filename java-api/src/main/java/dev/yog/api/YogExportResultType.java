package dev.yog.api;

import dev.yog.data.YogFrame;
import dev.yog.script.Result;

/** Typed result contract shared by scalar and recursive collection replies. */
public interface YogExportResultType<T, E> extends YogExportType {
    @Override Result<T,E> unpack(YogFrame.Unpacker in);
}
