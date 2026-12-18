/**
 * A level is shown exactly as written (it is also what the server gets), never translated. Which
 * levels a model offers comes from the backend (`capability::thinking`, `core/capabilities.ts`).
 */
export function effortLabel(level: string): string {
  return level;
}
