import { ConnectionProfile, SettingsPatch } from './types';

/** What switching to a connection profile saves: its server, key and model (and its limits, when the profile has them). */
export function profileSettings(p: ConnectionProfile): SettingsPatch & { model: string } {
  const change: SettingsPatch & { model: string } = {
    apiBase: p.apiBase,
    apiKey: p.apiKey,
    model: p.model,
  };
  if (p.maxTokens != null) change.maxTokens = p.maxTokens;
  if (p.contextLength != null) change.contextLength = p.contextLength;
  return change;
}

/** "127.0.0.1:1234" — the server of a profile without the scheme and the `/v1` path. */
export function serverLabel(apiBase: string): string {
  return apiBase
    .replace(/^https?:\/\//, '')
    .replace(/\/v1\/?$/, '')
    .replace(/\/$/, '');
}
