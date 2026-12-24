import java.io.File
import java.io.FileNotFoundException

class SnapshotMissingException(path: String) : Exception(path)

fun readSnapshot(path: String): ByteArray {
    try {
        return File(path).readBytes()
    } catch (e: FileNotFoundException) {
        throw SnapshotMissingException(path)
    }
}

fun restore(path: String, sink: (ByteArray) -> Unit): Boolean =
    try {
        sink(readSnapshot(path))
        true
    } catch (e: SnapshotMissingException) {
        false
    }
