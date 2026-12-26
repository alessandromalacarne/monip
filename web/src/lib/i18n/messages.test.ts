import { describe, expect, it } from 'vitest';
import { messages } from './index';

function placeholders(template: string): string[] {
  return [...template.matchAll(/\{(\w+)\}/g)].map((match) => match[1]).sort();
}

describe('message catalogues', () => {
  it('gives every locale the same keys', () => {
    const enKeys = Object.keys(messages.en).sort();
    for (const locale of Object.keys(messages) as (keyof typeof messages)[]) {
      expect(Object.keys(messages[locale]).sort()).toEqual(enKeys);
    }
    expect(enKeys.length).toBeGreaterThan(0);
  });

  it('has no empty translations', () => {
    for (const catalogue of Object.values(messages)) {
      for (const value of Object.values(catalogue)) {
        expect(value.trim()).not.toBe('');
      }
    }
  });

  it('uses the same placeholders in every locale', () => {
    for (const key of Object.keys(
      messages.en,
    ) as (keyof typeof messages.en)[]) {
      expect(placeholders(messages['pt-BR'][key]), key).toEqual(
        placeholders(messages.en[key]),
      );
    }
  });
});
