/**
 * Joins titles as you type to the search box of each page (D709). The unit
 * tests cover `titles.ts`; the browser tests cover this module.
 */
import { suggester, titlesOf } from "./titles.ts";

const box = document.querySelector<HTMLInputElement>("#site-q");
if (box) {
  const list = document.createElement("datalist");
  list.id = "site-titles";
  box.after(list);
  box.setAttribute("list", list.id);
  box.setAttribute("autocomplete", "off");
  const ask = async (prefix: string) => {
    const answer = await fetch(`/api/titles?prefix=${encodeURIComponent(prefix)}`);
    return answer.ok ? titlesOf(await answer.json()) : [];
  };
  const show = (titles: string[]) => {
    list.replaceChildren(
      ...titles.map((t) => {
        const option = document.createElement("option");
        option.value = t;
        return option;
      }),
    );
  };
  const input = suggester(ask, show);
  box.addEventListener("input", () => input(box.value));
}
