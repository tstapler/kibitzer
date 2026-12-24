import logging
import sqlite3

log = logging.getLogger(__name__)


def find_user(conn, user_id):
    try:
        row = conn.execute(
            "select name, email from users where id = ?", (user_id,)
        ).fetchone()
        return {"name": row[0], "email": row[1]}
    except (TypeError, sqlite3.Error) as exc:
        log.error("lookup of user %s failed: %s", user_id, exc)
        return None


def greeting(conn, user_id):
    user = find_user(conn, user_id)
    if user is None:
        return "Hello, stranger"
    return f"Hello, {user['name']}"
