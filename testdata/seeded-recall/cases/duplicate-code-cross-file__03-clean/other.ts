import { Client } from "./code";
import { collectActive } from "./shared";

export async function exportActive(client: Client): Promise<string> {
  return JSON.stringify(await collectActive(client));
}
