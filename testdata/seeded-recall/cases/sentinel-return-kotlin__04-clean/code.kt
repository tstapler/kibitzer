data class User(val name: String, val email: String)

interface UserStore {
    fun fetch(id: Long): Map<String, String>
}

class UserLookupException(id: Long, cause: Throwable) : Exception("lookup of user $id failed", cause)

fun findUser(store: UserStore, id: Long): User {
    try {
        val row = store.fetch(id)
        return User(row.getValue("name"), row.getValue("email"))
    } catch (e: NoSuchElementException) {
        throw UserLookupException(id, e)
    }
}

fun greeting(store: UserStore, id: Long): String =
    try {
        "Hello, ${findUser(store, id).name}"
    } catch (e: UserLookupException) {
        "Hello, stranger"
    }
