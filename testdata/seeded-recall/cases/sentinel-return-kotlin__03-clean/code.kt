import java.io.File
import java.io.IOException
import java.util.Properties

class SettingsException(path: String, cause: Throwable) : RuntimeException("cannot load $path", cause)

fun loadSettings(path: String): Properties {
    try {
        val props = Properties()
        File(path).inputStream().use { props.load(it) }
        return props
    } catch (e: IOException) {
        throw SettingsException(path, e)
    }
}

fun workerCount(path: String): Int =
    try {
        loadSettings(path).getProperty("workers", "4").toInt()
    } catch (e: SettingsException) {
        1
    }
