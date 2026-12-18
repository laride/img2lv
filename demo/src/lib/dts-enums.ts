import ts from 'typescript'
import source from '../../../index.d.ts?raw'

const sourceFile = ts.createSourceFile('index.d.ts', source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS)

function getStringEnumValues(enumName: string): string[] {
  for (const statement of sourceFile.statements) {
    if (!ts.isEnumDeclaration(statement) || statement.name.text !== enumName) continue

    return statement.members.map((member) => {
      if (member.initializer && ts.isStringLiteral(member.initializer)) return member.initializer.text
      return member.name.getText(sourceFile)
    })
  }

  throw new Error(`Could not find enum ${enumName} in img2lv/index.d.ts`)
}

// The public enum includes LVGL formats that the image encoder cannot produce.
const unsupportedFormats = new Set(['UNKNOWN', 'RAW', 'RAW_ALPHA'])
export const COLOR_FORMATS = getStringEnumValues('ColorFormat').filter((format) => !unsupportedFormats.has(format))
export const COMPRESS_METHODS = getStringEnumValues('CompressMethod')
