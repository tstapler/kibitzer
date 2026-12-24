export interface Db {
  get(key: string): Promise<string>;
}

export interface User {
  name: string;
  email: string;
}

export class UserLookupError extends Error {}

export async function findUser(db: Db, id: string): Promise<User> {
  try {
    const raw = await db.get(`user:${id}`);
    return JSON.parse(raw) as User;
  } catch (err) {
    throw new UserLookupError(`lookup of user ${id} failed: ${String(err)}`);
  }
}

export async function greeting(db: Db, id: string): Promise<string> {
  try {
    const user = await findUser(db, id);
    return `Hello, ${user.name}`;
  } catch (err) {
    if (err instanceof UserLookupError) return "Hello, stranger";
    throw err;
  }
}
