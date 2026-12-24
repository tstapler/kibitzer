import java.io.File
import java.io.IOException
import java.util.Properties

fun loadSettings(path: String): Properties? {
    try {
        val props = Properties()
        File(path).inputStream().use { props.load(it) }
        return props
    } catch (e: IOException) {
        System.err.println("cannot load $path: ${e.message}")
        return null
    }
}

fun workerCount(path: String): Int {
    val props = loadSettings(path) ?: return 1
    return props.getProperty("workers", "4").toInt()
}
