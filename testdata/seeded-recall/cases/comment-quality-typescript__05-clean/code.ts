export async function fetchJson(url: string): Promise<unknown> {
  const response = await fetch(url);
  // fetch only rejects on network errors, so check the status ourselves
  if (!response.ok) {
    throw new Error(`HTTP ${response.status} for ${url}`);
  }
  return response.json();
}
