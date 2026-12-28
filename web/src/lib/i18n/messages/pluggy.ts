export const enPluggy = {
  'pluggy.title': 'Monip — pluggy',
  'pluggy.heading': 'Pluggy Bank Sync',
  'pluggy.subtitle':
    'Credentials stay strictly in this browser. Only BANK accounts in BRL sync.',
  'pluggy.changeCredentials': 'Change credentials',
  'pluggy.notEnabledBefore':
    'Pluggy is not enabled on this server. This build was compiled without the',
  'pluggy.notEnabledAfter': 'feature.',
  'pluggy.loadError': 'Could not load Pluggy accounts',
  'pluggy.credentialsRequired':
    'All three Pluggy credential fields are required.',
  'pluggy.validateCredentialsError': 'Could not validate Pluggy credentials',
  'pluggy.syncError': 'Could not sync transactions',
  'pluggy.openingError': 'Could not post opening balance',
  'pluggy.credentialsHeading': 'Pluggy credentials',
  'pluggy.credentialsHint':
    'Your Pluggy credentials stay in this browser and are sent with each request; the server does not store them.',
  'pluggy.clientId': 'Client ID',
  'pluggy.clientSecret': 'Client secret',
  'pluggy.itemId': 'Item ID',
  'pluggy.saveCredentials': 'Save credentials',
  'pluggy.syncParams': 'Sync parameters',
  'pluggy.accountLabel': 'Pluggy account',
  'pluggy.chooseAccount': 'Choose a Pluggy account…',
  'pluggy.onlyBank':
    'Only BANK accounts in BRL can be synced; other accounts are listed but not imported.',
  'pluggy.walletLabel': 'Monip wallet',
  'pluggy.noWalletsBefore': 'No wallet accounts yet. Add one on the',
  'pluggy.noWalletsAfter': 'first.',
  'pluggy.fromOptional': 'From (optional)',
  'pluggy.toOptional': 'To (optional)',
  'pluggy.leaveDatesBlank': 'Leave the dates blank to sync the last 90 days.',
  'pluggy.syncing': 'Syncing…',
  'pluggy.syncNow': 'Sync transactions',
  'pluggy.noAccountsFound':
    'No Pluggy accounts found for the configured connection.',
  'pluggy.emptyReport':
    'Run a sync to see created, duplicates and skipped transactions here.',
  'pluggy.report': 'Sync report',
  'pluggy.created': 'Created',
  'pluggy.duplicates': 'Duplicates',
  'pluggy.skippedPending': 'Skipped (pending)',
  'pluggy.skippedNoCounterparty': 'Skipped (no counterparty)',
  'pluggy.skippedUnsupported': 'Skipped (unsupported)',
  'pluggy.skippedNameCollision': 'Skipped (name collision)',
  'pluggy.balanceCheck': 'Balance check against Pluggy',
  'pluggy.pluggySaysBefore': 'Pluggy says this account has',
  'pluggy.pluggySaysAfter': '(read when this sync started).',
  'pluggy.monipShowsBefore': 'Monip shows',
  'pluggy.monipShowsAfter':
    'for “{name}”, counting only the transactions imported so far.',
  'pluggy.thisWallet': 'this wallet',
  'pluggy.theyMatch': 'They match. Nothing to post.',
  'pluggy.differenceBefore': 'The difference is',
  'pluggy.differenceAfter':
    '({pluggy} − {wallet}). That difference is the balance from before the first imported transaction.',
  'pluggy.openingExplain':
    'Monip will not post this by itself. If you press the button below, Monip creates exactly one transaction: {amount} to “{name}” and {negAmount} to the equity account “Opening balance”, dated the day before your earliest imported transaction. You can delete it later like any other transaction. Pressing it again creates nothing.',
  'pluggy.openingSavingsNote':
    'This only covers the wallet itself. Money reserved in savings buckets inside it has its own separate opening balances, which Pluggy does not report — those stay as they are.',
  'pluggy.skippedNote_one':
    'Note: this sync skipped {count} transaction. A missing transaction would be counted inside the difference above, so only post if that skip is expected — otherwise sync again first.',
  'pluggy.skippedNote_other':
    'Note: this sync skipped {count} transactions. A missing transaction would be counted inside the difference above, so only post if those skips are expected — otherwise sync again first.',
  'pluggy.posting': 'Posting…',
  'pluggy.postOpening': 'Post opening balance of {amount}',
  'pluggy.openingPosted':
    'Opening balance posted. “{name}” is now {amount} in Monip. Run the sync again to verify the difference is zero.',
  'pluggy.openingAlreadyPosted':
    'This opening balance was already posted earlier, so nothing was created again. Run the sync again to verify the difference.',
  'pluggy.balanceUnknown':
    'Pluggy did not report a balance for this account, so Monip cannot check whether the wallet matches.',
  'pluggy.nameCollisions': 'Name collisions',
  'pluggy.collisionsHintBefore':
    'These savings names are already used by an account that is not a savings account of this wallet, so their transactions were skipped. Rename one of them on the',
  'pluggy.collisionsHintAfter': 'and sync again.',
  'pluggy.collisionLine': '{name} — {kind} account #{id}',
  'pluggy.skippedTransactions': 'Skipped transactions',
  'pluggy.counterparty': 'Counterparty',
  'pluggy.reason': 'Reason',
  'pluggy.reason.pending': 'Pending',
  'pluggy.reason.unknown_status': 'Unknown status',
  'pluggy.reason.unsupported_amount': 'Unsupported amount',
  'pluggy.reason.invalid_date': 'Invalid date',
  'pluggy.reason.no_counterparty': 'No counterparty',
  'pluggy.reason.name_collision': 'Name collision',
  'pluggy.reason.sign_mismatch': 'Sign mismatch',
} as const;

export const ptPluggy: Record<keyof typeof enPluggy, string> = {
  'pluggy.title': 'Monip — pluggy',
  'pluggy.heading': 'Sincronização com o Pluggy',
  'pluggy.subtitle':
    'As credenciais ficam só neste navegador. Apenas contas BANK em BRL são sincronizadas.',
  'pluggy.changeCredentials': 'Trocar credenciais',
  'pluggy.notEnabledBefore':
    'O Pluggy não está habilitado neste servidor. Esta versão foi compilada sem o recurso',
  'pluggy.notEnabledAfter': '.',
  'pluggy.loadError': 'Não foi possível carregar as contas do Pluggy',
  'pluggy.credentialsRequired':
    'Os três campos de credenciais do Pluggy são obrigatórios.',
  'pluggy.validateCredentialsError':
    'Não foi possível validar as credenciais do Pluggy',
  'pluggy.syncError': 'Não foi possível sincronizar as transações',
  'pluggy.openingError': 'Não foi possível lançar o saldo inicial',
  'pluggy.credentialsHeading': 'Credenciais do Pluggy',
  'pluggy.credentialsHint':
    'Suas credenciais do Pluggy ficam neste navegador e são enviadas em cada requisição; o servidor não as armazena.',
  'pluggy.clientId': 'Client ID',
  'pluggy.clientSecret': 'Client secret',
  'pluggy.itemId': 'Item ID',
  'pluggy.saveCredentials': 'Salvar credenciais',
  'pluggy.syncParams': 'Parâmetros de sincronização',
  'pluggy.accountLabel': 'Conta Pluggy',
  'pluggy.chooseAccount': 'Escolha uma conta Pluggy…',
  'pluggy.onlyBank':
    'Apenas contas BANK em BRL podem ser sincronizadas; as outras contas são listadas, mas não importadas.',
  'pluggy.walletLabel': 'Carteira Monip',
  'pluggy.noWalletsBefore': 'Nenhuma carteira ainda. Adicione uma na',
  'pluggy.noWalletsAfter': 'primeiro.',
  'pluggy.fromOptional': 'De (opcional)',
  'pluggy.toOptional': 'Até (opcional)',
  'pluggy.leaveDatesBlank':
    'Deixe as datas em branco para sincronizar os últimos 90 dias.',
  'pluggy.syncing': 'Sincronizando…',
  'pluggy.syncNow': 'Sincronizar transações',
  'pluggy.noAccountsFound':
    'Nenhuma conta Pluggy encontrada para a conexão configurada.',
  'pluggy.emptyReport':
    'Rode uma sincronização para ver aqui as transações criadas, duplicadas e ignoradas.',
  'pluggy.report': 'Relatório da sincronização',
  'pluggy.created': 'Criadas',
  'pluggy.duplicates': 'Duplicadas',
  'pluggy.skippedPending': 'Ignoradas (pendentes)',
  'pluggy.skippedNoCounterparty': 'Ignoradas (sem contraparte)',
  'pluggy.skippedUnsupported': 'Ignoradas (não suportadas)',
  'pluggy.skippedNameCollision': 'Ignoradas (colisão de nome)',
  'pluggy.balanceCheck': 'Conferência de saldo com o Pluggy',
  'pluggy.pluggySaysBefore': 'O Pluggy informa saldo de',
  'pluggy.pluggySaysAfter': '(lido quando esta sincronização começou).',
  'pluggy.monipShowsBefore': 'O Monip mostra',
  'pluggy.monipShowsAfter':
    'para “{name}”, contando apenas as transações importadas até agora.',
  'pluggy.thisWallet': 'esta carteira',
  'pluggy.theyMatch': 'Os valores conferem. Nada a lançar.',
  'pluggy.differenceBefore': 'A diferença é',
  'pluggy.differenceAfter':
    '({pluggy} − {wallet}). Essa diferença é o saldo anterior à primeira transação importada.',
  'pluggy.openingExplain':
    'O Monip não lança isso automaticamente. Se você pressionar o botão abaixo, o Monip cria exatamente uma transação: {amount} para “{name}” e {negAmount} para a conta de patrimônio “Opening balance”, com data do dia anterior à sua primeira transação importada. Você pode excluí-la depois como qualquer outra transação. Pressionar de novo não cria outra.',
  'pluggy.openingSavingsNote':
    'Isso cobre só a própria carteira. O dinheiro reservado em poupanças dentro dela tem saldos iniciais separados, que o Pluggy não informa — eles ficam como estão.',
  'pluggy.skippedNote_one':
    'Nota: esta sincronização ignorou {count} transação. Uma transação faltante seria contada dentro da diferença acima, então só lance se esse pulo era esperado — senão sincronize de novo primeiro.',
  'pluggy.skippedNote_other':
    'Nota: esta sincronização ignorou {count} transações. Uma transação faltante seria contada dentro da diferença acima, então só lance se esses pulos eram esperados — senão sincronize de novo primeiro.',
  'pluggy.posting': 'Lançando…',
  'pluggy.postOpening': 'Lançar saldo inicial de {amount}',
  'pluggy.openingPosted':
    'Saldo inicial lançado. “{name}” agora está em {amount} no Monip. Rode a sincronização de novo para conferir se a diferença zerou.',
  'pluggy.openingAlreadyPosted':
    'Este saldo inicial já tinha sido lançado antes, então nada foi criado de novo. Rode a sincronização de novo para conferir a diferença.',
  'pluggy.balanceUnknown':
    'O Pluggy não informou saldo para esta conta, então o Monip não consegue conferir se a carteira bate.',
  'pluggy.nameCollisions': 'Colisões de nome',
  'pluggy.collisionsHintBefore':
    'Esses nomes de poupança já são usados por uma conta que não é uma poupança desta carteira, então suas transações foram ignoradas. Renomeie um deles na',
  'pluggy.collisionsHintAfter': 'e sincronize de novo.',
  'pluggy.collisionLine': '{name} — conta {kind} #{id}',
  'pluggy.skippedTransactions': 'Transações ignoradas',
  'pluggy.counterparty': 'Contraparte',
  'pluggy.reason': 'Motivo',
  'pluggy.reason.pending': 'Pendente',
  'pluggy.reason.unknown_status': 'Status desconhecido',
  'pluggy.reason.unsupported_amount': 'Valor não suportado',
  'pluggy.reason.invalid_date': 'Data inválida',
  'pluggy.reason.no_counterparty': 'Sem contraparte',
  'pluggy.reason.name_collision': 'Colisão de nome',
  'pluggy.reason.sign_mismatch': 'Sinal incompatível',
};
