" Follows editors/vscode/syntax/rhai.tmLanguage.json.
if exists("b:current_syntax")
  finish
endif

syn keyword rhaiStatement return break continue throw try catch
syn keyword rhaiConditional if else switch
syn keyword rhaiRepeat for loop do while until
syn keyword rhaiKeyword let const private import export as in
syn keyword rhaiKeyword fn nextgroup=rhaiFunctionName skipwhite
syn keyword rhaiSelf this
syn keyword rhaiBoolean true false
syn match rhaiOperator "!in\>"
syn match rhaiOperator "[-+*/%=<>!&|^?]"
syn match rhaiFunctionName "\h\w*" contained
syn match rhaiFunctionCall "\<\h\w*\ze\s*("
syn match rhaiModule "\<\h\w*\ze::"

syn match rhaiNumber "\<\d[0-9_]*\%(\.\d[0-9_]*\)\=\%([eE][+-]\=\d[0-9_]*\)\="
syn match rhaiNumber "\<0[xX][0-9a-fA-F_]\+\>"
syn match rhaiNumber "\<0[oO][0-7_]\+\>"
syn match rhaiNumber "\<0[bB][01_]\+\>"

syn match rhaiEscape "\\\%([tnr\"'\\]\|x\x\{2}\|u\x\{4}\|U\x\{8}\|$\)" contained
syn region rhaiString start=+"+ skip=+\\.\|""+ end=+"+ end=+$+ contains=rhaiEscape
syn region rhaiString start=+\z(#\+\)"+ end=+"\z1+
syn match rhaiCharacter "'\%(\\\%([tnr\"'\\]\|x\x\{2}\|u\x\{4}\|U\x\{8}\)\|[^'\\]\)'" contains=rhaiEscape
syn region rhaiTemplate start=+`+ skip=+``+ end=+`+ contains=rhaiInterpolation
syn region rhaiInterpolation matchgroup=rhaiDelimiter start="\${" end="}" contained contains=TOP
" Braces inside an interpolation must not end it.
syn region rhaiBlock start="{" end="}" transparent

syn keyword rhaiTodo TODO FIXME XXX NOTE contained
" After the operators, so that `//` and `/*` win.
syn match rhaiComment "//.*$" contains=rhaiTodo,@Spell
syn match rhaiDocComment "//[/!]/\@!.*$" contains=rhaiTodo,@Spell
syn match rhaiShebang "\%^#!.*$"
syn region rhaiBlockComment start="/\*" end="\*/" contains=rhaiBlockComment,rhaiTodo,@Spell

syn sync minlines=200

hi def link rhaiStatement Statement
hi def link rhaiConditional Conditional
hi def link rhaiRepeat Repeat
hi def link rhaiKeyword Keyword
hi def link rhaiSelf Special
hi def link rhaiBoolean Boolean
hi def link rhaiOperator Operator
hi def link rhaiFunctionName Function
hi def link rhaiFunctionCall Function
hi def link rhaiModule Include
hi def link rhaiNumber Number
hi def link rhaiEscape SpecialChar
hi def link rhaiString String
hi def link rhaiCharacter Character
hi def link rhaiTemplate String
hi def link rhaiDelimiter Delimiter
hi def link rhaiTodo Todo
hi def link rhaiComment Comment
hi def link rhaiDocComment SpecialComment
hi def link rhaiShebang PreProc
hi def link rhaiBlockComment Comment

let b:current_syntax = "rhai"
