export interface Db {
  get(key: string): Promise<string>;
}

export interface User {
  name: string;
  email: string;
}

export async function findUser(db: Db, id: string): Promise<User | null> {
  try {
    const raw = await db.get(`user:${id}`);
    return JSON.parse(raw) as User;
  } catch (err) {
    console.error(`lookup of user ${id} failed`, err);
    return null;
  }
}

export async function greeting(db: Db, id: string): Promise<string> {
  const user = await findUser(db, id);
  return user === null ? "Hello, stranger" : `Hello, ${user.name}`;
}
