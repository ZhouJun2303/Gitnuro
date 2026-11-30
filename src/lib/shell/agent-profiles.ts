export function availableAgents<T extends { id: string; disabled?: boolean }>(
  profiles: readonly T[], locations: Record<string, string> | null,
) {
  return profiles.flatMap((profile) => {
    const found = locations?.[profile.id]?.trim();
    return found && !profile.disabled ? [{ profile, found }] : [];
  });
}
