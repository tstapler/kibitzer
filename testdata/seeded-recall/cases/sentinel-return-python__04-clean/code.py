import sqlite3


class UserLookupError(Exception):
    pass


def find_user(conn, user_id):
    try:
        row = conn.execute(
            "select name, email from users where id = ?", (user_id,)
        ).fetchone()
        return {"name": row[0], "email": row[1]}
    except (TypeError, sqlite3.Error) as exc:
        raise UserLookupError(f"user {user_id}") from exc


def greeting(conn, user_id):
    try:
        user = find_user(conn, user_id)
    except UserLookupError:
        return "Hello, stranger"
    return f"Hello, {user['name']}"
