export const enLogin = {
  'login.title': 'Monip — enter token',
  'login.heading': 'Enter token',
  'login.hintBefore': 'Paste the',
  'login.hintAfter':
    'configured on the server. It is stored only in this browser.',
  'login.tokenLabel': 'Token',
  'login.submit': 'Log in',
  'login.tokenRequired': 'Token is required',
  'login.invalidToken': 'Invalid token',
  'login.validateError': 'Could not validate token',
} as const;

export const ptLogin: Record<keyof typeof enLogin, string> = {
  'login.title': 'Monip — inserir token',
  'login.heading': 'Inserir token',
  'login.hintBefore': 'Cole o',
  'login.hintAfter':
    'configurado no servidor. Ele fica salvo só neste navegador.',
  'login.tokenLabel': 'Token',
  'login.submit': 'Entrar',
  'login.tokenRequired': 'Token é obrigatório',
  'login.invalidToken': 'Token inválido',
  'login.validateError': 'Não foi possível validar o token',
};
