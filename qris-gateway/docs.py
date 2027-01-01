# Python: README.md -> web/docs.html (pip install markdown). Run after editing the README.
import markdown
body = markdown.markdown(open("README.md", encoding="utf-8").read(), extensions=["tables", "fenced_code"])
head = '<link rel="stylesheet" href="https://fonts.googleapis.com/css2?family=Bricolage+Grotesque:wght@600;800&family=Plus+Jakarta+Sans:wght@500;700&display=swap"><style>/*ui*/</style>'
open("web/docs.html", "w", encoding="utf-8").write(f'<!doctype html><html lang="id"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Dokumentasi R3X QRIS</title>{head}<main class="doc"><a href="/">Dashboard</a>{body}</main></html>')
