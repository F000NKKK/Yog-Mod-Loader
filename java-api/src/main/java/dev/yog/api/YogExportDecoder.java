package dev.yog.api;

import dev.yog.data.YogFrame;

/** A wire descriptor that carries its decoded type without an erased Class. */
public interface YogExportDecoder<T> extends YogExportType {
    @Override T unpack(YogFrame.Unpacker in);
}
