import java.io.File
import java.io.FileNotFoundException

fun readSnapshot(path: String): ByteArray? {
    try {
        return File(path).readBytes()
    } catch (e: FileNotFoundException) {
        return null
    }
}

fun restore(path: String, sink: (ByteArray) -> Unit): Boolean {
    val data = readSnapshot(path) ?: return false
    sink(data)
    return true
}
