// An opponent's names beside their ids: a name with an id is a link to that rival's page.
export type NamePart = { name: string; id: string | null };

/** Pairs each name with the id at the same place; no id (a set with no record, or a short list) means plain text. */
export function nameParts(names: string[], ids: string[]): NamePart[] {
  return names.map((name, i) => ({ name, id: ids[i] ? ids[i] : null }));
}
