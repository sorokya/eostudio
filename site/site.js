// The page works without this file: figures then show their still picture.
(() => {
  "use strict";
  const calm = matchMedia("(prefers-reduced-motion: reduce)").matches;

  // Swap a figure's picture for its recording. It plays while on screen until paused.
  for (const figure of document.querySelectorAll("figure[data-video]")) {
    const still = figure.querySelector("img");
    const base = "media/" + figure.dataset.video;
    const video = document.createElement("video");
    video.width = still.width;
    video.height = still.height;
    video.poster = still.getAttribute("src");
    video.muted = video.loop = video.playsInline = true;
    video.preload = "none";
    video.setAttribute("aria-label", still.alt);
    for (const [ext, type] of [["webm", 'video/webm; codecs="vp09.01.10.08.03"'], ["mp4", "video/mp4"]]) {
      const source = document.createElement("source");
      source.src = `${base}.${ext}`;
      source.type = type;
      // No recording for this browser: keep the still picture.
      if (ext === "mp4") source.addEventListener("error", () => { video.replaceWith(still); button.remove(); });
      video.append(source);
    }
    const button = document.createElement("button");
    button.type = "button";
    let wanted = !calm;
    const label = () => { button.textContent = wanted ? "Pause" : "Play"; };
    label();
    button.addEventListener("click", () => {
      wanted = !wanted;
      label();
      if (wanted) video.play().catch(() => {}); else video.pause();
    });
    still.replaceWith(video);
    figure.querySelector("figcaption").prepend(button);
    new IntersectionObserver(([entry]) => {
      if (entry.isIntersecting && wanted) video.play().catch(() => {});
      else video.pause();
    }, { threshold: 0.35 }).observe(video);
  }

  // Theme buttons.
  const themeFigure = document.getElementById("theme-figure");
  const buttons = [...document.querySelectorAll(".themes button")];
  for (const button of buttons) {
    button.addEventListener("click", () => {
      for (const other of buttons) other.setAttribute("aria-pressed", String(other === button));
      const name = button.textContent;
      const img = themeFigure.querySelector("img");
      img.src = `media/${button.dataset.shot}.png`;
      img.alt = `EO Studio in the ${name} theme`;
      themeFigure.querySelector("figcaption span").textContent = name;
    });
  }

  // Mark the section being read in the contents tree.
  const links = new Map([...document.querySelectorAll(".tree a")].map((a) => [a.hash.slice(1), a]));
  const sections = [...document.querySelectorAll("main, section[id]")].filter((s) => links.has(s.id));
  const mark = () => {
    let current = sections[0];
    for (const section of sections) if (section.getBoundingClientRect().top < innerHeight / 3) current = section;
    if (innerHeight + scrollY >= document.documentElement.scrollHeight - 4) current = sections.at(-1);
    for (const [id, link] of links) id === current.id ? link.setAttribute("aria-current", "true") : link.removeAttribute("aria-current");
  };
  addEventListener("scroll", mark, { passive: true });
  mark();
})();
