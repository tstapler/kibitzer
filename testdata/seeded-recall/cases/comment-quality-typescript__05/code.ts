export async function fetchJson(url: string): Promise<unknown> {
  const response = await fetch(url);
  // console.log('fetched', url, response.status);
  if (!response.ok) {
    throw new Error(`HTTP ${response.status} for ${url}`);
  }
  return response.json();
}
