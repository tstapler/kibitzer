export interface AccountForm {
  username: string;
  email: string;
  displayName: string;
  locale: string;
  plan: string;
  referrer: string;
}

export function registerAccount(req: AccountForm): string {
  return `${req.username}|${req.email}|${req.displayName}|${req.locale}|${req.plan}|${req.referrer}`;
}
