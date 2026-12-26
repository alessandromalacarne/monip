import { enCommon, ptCommon } from './messages/common';
import { enDashboard, ptDashboard } from './messages/dashboard';
import { enAccounts, ptAccounts } from './messages/accounts';
import { enCategories, ptCategories } from './messages/categories';
import { enLogin, ptLogin } from './messages/login';
import { enTransactions, ptTransactions } from './messages/transactions';
import { enOperation, ptOperation } from './messages/operation';
import { enPluggy, ptPluggy } from './messages/pluggy';

export type Locale = 'en' | 'pt-BR';

export const SUPPORTED_LOCALES: readonly Locale[] = ['en', 'pt-BR'];

export const enMessages = {
  ...enCommon,
  ...enDashboard,
  ...enAccounts,
  ...enCategories,
  ...enLogin,
  ...enTransactions,
  ...enOperation,
  ...enPluggy,
};

/**
 * Every locale must provide every English key; the Portuguese catalogues are
 * typed as `Record<keyof typeof enMessages, string>` at the merge below, so a
 * missing translation is a compile error.
 */
export const messages: Record<
  Locale,
  Record<keyof typeof enMessages, string>
> = {
  en: enMessages,
  'pt-BR': {
    ...ptCommon,
    ...ptDashboard,
    ...ptAccounts,
    ...ptCategories,
    ...ptLogin,
    ...ptTransactions,
    ...ptOperation,
    ...ptPluggy,
  },
};

type PluralBase<K extends string> = K extends `${infer Base}_one`
  ? Base
  : K extends `${infer Base}_other`
    ? Base
    : never;

/**
 * Keys accepted by `t()`: plain keys plus the base of each `_one`/`_other`
 * pair (for example `dashboard.walletBadge` selects its plural variant from
 * the `count` parameter).
 */
export type MessageKey =
  | Exclude<
      keyof typeof enMessages,
      | `${PluralBase<keyof typeof enMessages>}_one`
      | `${PluralBase<keyof typeof enMessages>}_other`
    >
  | PluralBase<keyof typeof enMessages>;
