export function accountName(user?: { username?: string | null; email?: string | null } | null): string {
  return user?.username?.trim() || user?.email?.trim().split('@')[0] || ''
}
