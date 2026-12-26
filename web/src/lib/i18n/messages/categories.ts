export const enCategories = {
  'categories.title': 'Monip — categories',
  'categories.heading': 'Categories',
  'categories.hint': 'Delete clears a category from its transactions.',
  'categories.loadError': 'Could not load categories',
  'categories.saveError': 'Could not save category',
  'categories.deleteError': 'Could not delete category',
  'categories.newCategory': 'New category',
  'categories.editCategory': 'Edit category',
  'categories.namePlaceholder': 'e.g. Food',
  'categories.addCategory': 'Add category',
  'categories.saveCategory': 'Save category',
  'categories.empty': 'No categories yet. Add your first category above.',
} as const;

export const ptCategories: Record<keyof typeof enCategories, string> = {
  'categories.title': 'Monip — categorias',
  'categories.heading': 'Categorias',
  'categories.hint': 'Excluir limpa a categoria de suas transações.',
  'categories.loadError': 'Não foi possível carregar as categorias',
  'categories.saveError': 'Não foi possível salvar a categoria',
  'categories.deleteError': 'Não foi possível excluir a categoria',
  'categories.newCategory': 'Nova categoria',
  'categories.editCategory': 'Editar categoria',
  'categories.namePlaceholder': 'ex.: Alimentação',
  'categories.addCategory': 'Adicionar categoria',
  'categories.saveCategory': 'Salvar categoria',
  'categories.empty':
    'Nenhuma categoria ainda. Adicione sua primeira categoria acima.',
};
