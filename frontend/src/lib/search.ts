/** Whether every word of `query` appears somewhere in `values`, ignoring case. */
export function matches(query: string, values: string[]): boolean {
  const text = values.join('\n').toLowerCase()
  return query.toLowerCase().split(/\s+/).every((word) => text.includes(word))
}
