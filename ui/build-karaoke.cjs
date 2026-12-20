// Package the silent Glass demo without changing the regular player's defaults.
const fs = require('node:fs')
const path = require('node:path')
const assert = require('node:assert/strict')

function read(file) {
  return fs.readFileSync(path.join(__dirname, file), 'utf8').replace(/^\uFEFF/, '')
}

function replace(source, marker, replacement) {
  assert(source.includes(marker), 'Missing preview marker: ' + marker)
  return source.replace(marker, () => replacement)
}

const player = replace(read('player.js'), "let mode = 'album'", "let mode = 'glass'")
let html = replace(read('index.html'), '<html lang="en">', '<html lang="en" data-karaoke-demo>')
html = replace(html, '<link rel="stylesheet" href="player.css">', '<style>' + read('player.css') + '</style>')
html = replace(html, '<script src="player.js"></script>', '<script>' + player + '</script>')
html = replace(html, '<script src="preview.js"></script>', '<script>' + read('preview.js') + '</script>')

const output = path.join(__dirname, 'dist')
fs.mkdirSync(output, {recursive:true})
fs.writeFileSync(path.join(output, 'Karaoke.html'), html)
