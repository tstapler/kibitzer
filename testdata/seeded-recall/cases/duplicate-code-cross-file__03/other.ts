import { Client, Item } from "./code";

export async function exportActive(client: Client): Promise<string> {
  const out: Item[] = [];
  let cursor: string | undefined;
  do {
    const page = await client.list({ cursor, limit: 100 });
    for (const item of page.items) {
      if (!item.deletedAt) out.push(item);
    }
    cursor = page.next;
  } while (cursor);
  return JSON.stringify(out);
}
