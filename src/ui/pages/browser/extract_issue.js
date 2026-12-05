function extractIssue(request) {
  const reader = document.querySelector(".reader-view");
  if (!reader) return null;

  const issues = [{ heading: null, pages: [] }];
  for (const element of reader.querySelectorAll("img.reader__item, .chapter-separator")) {
    if (element.matches(".chapter-separator")) {
      issues.push({ heading: element.textContent.trim(), pages: [] });
    } else if (element.getAttribute("src")) {
      issues[issues.length - 1].pages.push(element);
    }
  }
  const found = issues.filter((issue) => issue.pages.length > 0);
  const keyOf = (issue) => issue.pages[0].getAttribute("src");

  let issue;
  if (request.key === null) {
    const middle = window.innerHeight / 2;
    issue = found[0];
    for (const candidate of found) {
      if (candidate.pages[0].getBoundingClientRect().top <= middle) issue = candidate;
    }
  } else {
    issue = found.find((candidate) => keyOf(candidate) === request.key);
  }
  if (!issue) return null;

  const pages = issue.pages.map((image, index) => {
    const retried = request.retry.includes(index);
    if (request.key !== null) {
      image.loading = "eager";
      if (retried) {
        const source = image.getAttribute("src");
        image.removeAttribute("src");
        image.setAttribute("src", source);
      }
    }
    let state = "pending";
    if (!retried && image.complete) state = image.naturalWidth > 0 ? "loaded" : "failed";
    return { src: image.currentSrc || image.src, state };
  });

  if (request.key !== null) {
    const next = pages.findIndex((page) => page.state !== "loaded");
    issue.pages[next < 0 ? pages.length - 1 : next].scrollIntoView({ block: "center" });
  }

  return {
    key: keyOf(issue),
    heading: issue.heading,
    title: document.title,
    url: location.href,
    pages,
  };
}
