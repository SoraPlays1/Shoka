import { ar } from "./ar";
import { en } from "./en";

const ISOLATE = String.fromCharCode(0x2068);
const END_ISOLATE = String.fromCharCode(0x2069);

/** Either plain text, or one text per plural form. `{n}` is replaced with the number. */
export type Message = string | ({ other: string } & Partial<Record<Intl.LDMLPluralRule, string>>);
export type Key = keyof typeof en;
export type Lang = "en" | "ar";

const messages: Record<Lang, Record<Key, Message>> = { en, ar };
/** Western digits in both languages, to match the numbers in chapter names. */
const locale = { en: "en", ar: "ar-u-nu-latn" };

class I18n {
  lang = $state<Lang>("en");
  rtl = $derived(this.lang === "ar");
  private plurals = $derived(new Intl.PluralRules(this.lang));
  private numbers = $derived(new Intl.NumberFormat(locale[this.lang]));
  private days = $derived(new Intl.DateTimeFormat(locale[this.lang], { day: "numeric", month: "long", year: "numeric" }));
  private relative = $derived(new Intl.RelativeTimeFormat(locale[this.lang], { numeric: "auto" }));

  use(lang: Lang) {
    this.lang = lang;
    document.documentElement.lang = lang;
    document.documentElement.dir = lang === "ar" ? "rtl" : "ltr";
  }

  has(key: string) {
    return key in en;
  }

  t(key: Key, values: Record<string, string | number> = {}) {
    const message = messages[this.lang][key];
    const text = typeof message === "string" ? message : (message[this.plurals.select(Number(values.n ?? 0))] ?? message.other);
    return text.replace(/\{(\w+)\}/g, (_, name) => {
      const value = values[name];
      // The invisible marks keep, say, an English title from scrambling an Arabic sentence around it.
      return typeof value === "number" ? this.numbers.format(value) : value ? ISOLATE + value + END_ISOLATE : "";
    });
  }

  number(n: number) {
    return this.numbers.format(n);
  }

  /** "a, b and c" */
  list(names: string[]) {
    return new Intl.ListFormat(locale[this.lang]).format(names.map((n) => ISOLATE + n + END_ISOLATE));
  }

  /** "today", "yesterday", or the date. */
  day(seconds: number) {
    const date = new Date(seconds * 1000);
    const midnight = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
    const ago = Math.round((midnight(new Date()) - midnight(date)) / 86_400_000);
    return ago <= 1 ? this.relative.format(-ago, "day") : this.days.format(date);
  }

  language(code: string) {
    if (!code || ["all", "other", "multi"].includes(code)) return this.t("allLanguages");
    try {
      return new Intl.DisplayNames([this.lang], { type: "language" }).of(code) ?? code;
    } catch {
      return code;
    }
  }
}

export const i18n = new I18n();
export const t = (key: Key, values?: Record<string, string | number>) => i18n.t(key, values);
