data class User(val name: String, val email: String)

interface UserStore {
    fun fetch(id: Long): Map<String, String>
}

fun findUser(store: UserStore, id: Long): User? {
    try {
        val row = store.fetch(id)
        return User(row.getValue("name"), row.getValue("email"))
    } catch (e: NoSuchElementException) {
        System.err.println("lookup of user $id failed: ${e.message}")
        return null
    }
}

fun greeting(store: UserStore, id: Long): String {
    val user = findUser(store, id)
    return if (user == null) "Hello, stranger" else "Hello, ${user.name}"
}
