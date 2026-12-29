export const enAccounts = {
  'accounts.title': 'Monip — accounts',
  'accounts.heading': 'Accounts',
  'accounts.hint': 'In-use accounts cannot be deleted.',
  'accounts.saveError': 'Could not save account',
  'accounts.deleteError': 'Could not delete account',
  'accounts.newAccount': 'New account',
  'accounts.editAccount': 'Edit account',
  'accounts.namePlaceholder': 'e.g. Wallet',
  'accounts.parentWallet': 'Parent wallet',
  'accounts.addAccount': 'Add account',
  'accounts.saveAccount': 'Save account',
  'accounts.empty': 'No accounts yet. Add your first account above.',
} as const;

export const ptAccounts: Record<keyof typeof enAccounts, string> = {
  'accounts.title': 'Monip — contas',
  'accounts.heading': 'Contas',
  'accounts.hint': 'Contas em uso não podem ser excluídas.',
  'accounts.saveError': 'Não foi possível salvar a conta',
  'accounts.deleteError': 'Não foi possível excluir a conta',
  'accounts.newAccount': 'Nova conta',
  'accounts.editAccount': 'Editar conta',
  'accounts.namePlaceholder': 'ex.: Carteira',
  'accounts.parentWallet': 'Carteira pai',
  'accounts.addAccount': 'Adicionar conta',
  'accounts.saveAccount': 'Salvar conta',
  'accounts.empty': 'Nenhuma conta ainda. Adicione sua primeira conta acima.',
};
