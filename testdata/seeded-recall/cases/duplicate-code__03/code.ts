export interface Item {
  id: string;
  deletedAt?: string;
}

export interface Page {
  items: Item[];
  next?: string;
}

export interface Client {
  list(args: { cursor?: string; limit: number }): Promise<Page>;
}

export async function listActive(client: Client): Promise<Item[]> {
  const out: Item[] = [];
  let cursor: string | undefined;
  do {
    const page = await client.list({ cursor, limit: 100 });
    for (const item of page.items) {
      if (!item.deletedAt) out.push(item);
    }
    cursor = page.next;
  } while (cursor);
  return out;
}

export async function listActiveIds(client: Client): Promise<string[]> {
  const out: Item[] = [];
  let cursor: string | undefined;
  do {
    const page = await client.list({ cursor, limit: 100 });
    for (const item of page.items) {
      if (!item.deletedAt) out.push(item);
    }
    cursor = page.next;
  } while (cursor);
  const ids = out.map((item) => item.id);
  ids.sort();
  return ids;
}
