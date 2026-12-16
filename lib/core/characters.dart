import 'package:flutter/services.dart';

import 'native_core.dart';

/// A posable character bundled with the app.
class CharacterDef {
  const CharacterDef(this.id, this.name, this.asset);

  /// Stored in works that use it; never change it.
  final String id;
  final String name;
  final String asset;
}

const characters = <CharacterDef>[
  CharacterDef('netai', 'NETAI', 'assets/characters/netai.glb'),
];

bool _loaded = false;

/// Registers the bundled characters with the core (once). Works containing a character can
/// only be opened after this.
Future<void> loadCharacters() async {
  if (_loaded) return;
  for (final c in characters) {
    try {
      final data = await rootBundle.load(c.asset);
      registerCharacter(c.id, data.buffer.asUint8List(data.offsetInBytes, data.lengthInBytes));
    } catch (_) {
      // A missing or broken asset only means that character cannot be used.
    }
  }
  _loaded = true;
}
