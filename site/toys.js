// The beeper: page through the messages, or delete them.
{
  const pager = document.querySelector(".pager");
  const messages = [
    ["MAIL", "Your parcel is late.\nIt fell out of a van."],
    ["DISK", "97% full.\nHave you tried the\nwindow?"],
    ["CALENDAR", "Stand-up in 5 min.\nYou are already\nstanding."],
  ];
  let at = 0;
  pager.addEventListener("click", ({ target }) => {
    const press = target.dataset.p;
    if (!press) return;
    if (press === "d") {
      messages.splice(at, 1);
      if (at === messages.length) at = 0;
    } else if (messages.length) {
      at = (at + Number(press) + messages.length) % messages.length;
    }
    const [app, text] = messages[at] ?? ["NO MESSAGES", "\nPeace at last."];
    const count = messages.length ? ` ${at + 1}/${messages.length}` : "";
    pager.querySelector("pre").textContent = `${app}${count}\n${text}`;
  });
}

// The key: each letter cuts a tooth, which has the same depth whatever you type.
{
  const toy = document.querySelector(".keytoy");
  const input = toy.querySelector("input");
  const words = toy.querySelector("p");
  const DEPTHS = [14, 22, 10, 18, 24, 12, 20, 9, 17, 13];
  const cut = () => {
    let blade = "M74 32H306V60";
    for (let i = Math.min(input.value.length, DEPTHS.length) - 1; i >= 0; i--) {
      const x = 88 + i * 21;
      blade += `H${x + 18}L${x + 10} ${60 - DEPTHS[i]}L${x + 2} 60`;
    }
    toy.querySelector(".blade").setAttribute("d", `${blade}H74Z`);
  };
  input.addEventListener("input", () => {
    words.textContent = input.value ? "Now press Enter." : "Every letter cuts a tooth.";
    cut();
  });
  input.addEventListener("keydown", (event) => {
    if (event.key !== "Enter") return;
    words.textContent = input.value ? "It opened. It always does." : "A blank key. Try a letter.";
    input.value = "";
    cut();
  });
  // A reload may bring back what was typed.
  cut();
}
