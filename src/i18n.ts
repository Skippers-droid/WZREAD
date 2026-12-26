import i18n from 'i18next';
import { initReactI18next } from 'react-i18next';

export type SupportedLanguage = 'en' | 'es' | 'fr' | 'de' | 'pt';

export const LANGUAGES: { code: SupportedLanguage; label: string; name: string }[] = [
  { code: 'en', label: 'English', name: 'English' },
  { code: 'es', label: 'Español', name: 'Spanish' },
  { code: 'fr', label: 'Français', name: 'French' },
  { code: 'de', label: 'Deutsch', name: 'German' },
  { code: 'pt', label: 'Português', name: 'Portuguese' },
];

const DEFAULT_LANGUAGE: SupportedLanguage = 'en';

const base = import.meta.env.BASE_URL || '/';

const publicBackend: any = {
  type: 'backend',
  init: () => {},
  read: (language: string, _namespace: string, callback: (err: unknown, data?: unknown) => void) => {
    fetch(`${base}languages/${language}.json`)
      .then((res) => {
        if (!res.ok) throw new Error(`Failed to load language ${language}: ${res.status}`);
        return res.json();
      })
      .then((data) => callback(null, data))
      .catch((err) => callback(err, false));
  },
};

i18n.use(publicBackend).use(initReactI18next).init({
  lng: DEFAULT_LANGUAGE,
  fallbackLng: 'en',
  supportedLngs: LANGUAGES.map((l) => l.code),
  ns: ['translation'],
  defaultNS: 'translation',
  interpolation: {
    escapeValue: false,
  },
  missingKeyHandler: false,
  react: {
    useSuspense: false,
  },
});

export default i18n;
