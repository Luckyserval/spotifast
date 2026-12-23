#!/usr/bin/env bash
# Une la versión $1 del Spotifast original con esta rama, tomando como base
# la versión que ya contiene (.github/version-original), y deja un commit.
# Ignora los flujos de trabajo del original: el fork solo usa el suyo.
# Si algún cambio choca, muestra los archivos y termina con error sin tocar nada.
set -euo pipefail
nueva=$1
base=$(tr -d '[:space:]' < .github/version-original)
for tag in "$base" "$nueva"; do
  [[ $tag =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "Versión no válida: $tag" >&2; exit 2; }
  git fetch --quiet --no-tags https://github.com/crmne/spotifast.git "refs/tags/$tag:refs/original/$tag"
done

# El commit de una versión del original sin sus flujos de trabajo.
sin_flujos() {
  local indice arbol
  indice=$(mktemp -u)
  GIT_INDEX_FILE=$indice git read-tree "refs/original/$1^{commit}"
  GIT_INDEX_FILE=$indice git rm -rq --cached --ignore-unmatch .github/workflows
  arbol=$(GIT_INDEX_FILE=$indice git write-tree)
  rm -f "$indice"
  git commit-tree "$arbol" -m "$1"
}
antes=$(sin_flujos "$base")
despues=$(sin_flujos "$nueva")
if ! resultado=$(git merge-tree --write-tree --name-only --merge-base="$antes" HEAD "$despues"); then
  echo "::error::Spotifast $nueva choca con las mejoras; hay que unirlo a mano:" >&2
  echo "$resultado" >&2
  exit 1
fi
git read-tree -m -u HEAD "$(head -n1 <<< "$resultado")"
echo "$nueva" > .github/version-original
git add .github/version-original
git commit --quiet -m "Unir Spotifast $nueva"
echo "Unida la versión $nueva"
