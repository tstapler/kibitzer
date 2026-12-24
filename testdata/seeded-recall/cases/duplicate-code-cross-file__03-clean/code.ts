import { collectActive } from "./shared";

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
  return collectActive(client);
}
