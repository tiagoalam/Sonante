package org.sonante.remote

import android.content.res.Configuration
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import java.util.Locale

@RunWith(AndroidJUnit4::class)
class DiscoveryStringsTest {
    @Test
    fun discoveryActionsAndResultStatesAreFriendlyInEnglishAndBrazilianPortuguese() {
        val base = InstrumentationRegistry.getInstrumentation().targetContext
        val english = base.createConfigurationContext(Configuration(base.resources.configuration).apply {
            setLocale(Locale.ENGLISH)
        })
        val portuguese = base.createConfigurationContext(Configuration(base.resources.configuration).apply {
            setLocale(Locale.forLanguageTag("pt-BR"))
        })

        assertEquals("Help and privacy", english.getString(R.string.support_links))
        assertEquals("Privacy policy", english.getString(R.string.privacy_policy))
        assertEquals("Ajuda e privacidade", portuguese.getString(R.string.support_links))
        assertEquals("Política de privacidade", portuguese.getString(R.string.privacy_policy))
        assertEquals("Device found", english.getString(R.string.discovered_server_found))
        assertEquals("Connect", english.getString(R.string.use_discovered_server))
        assertEquals("Find devices", english.getString(R.string.discover_servers))
        assertEquals("Add a device manually", english.getString(R.string.add_server))
        assertEquals(
            "Use Sonante Remote on a trusted local network. HTTP communication is not encrypted.",
            english.getString(R.string.http_warning),
        )
        assertEquals("Equipamento encontrado", portuguese.getString(R.string.discovered_server_found))
        assertEquals("Conectar", portuguese.getString(R.string.use_discovered_server))
        assertEquals("Buscar equipamentos", portuguese.getString(R.string.discover_servers))
        assertEquals("Adicionar equipamento manualmente", portuguese.getString(R.string.add_server))
        assertEquals(
            "Utilize o Sonante Remote em uma rede local confiável. A comunicação HTTP não é criptografada.",
            portuguese.getString(R.string.http_warning),
        )
        assertEquals("Search complete. Select a device to connect.", english.getString(R.string.discovery_finished))
        assertEquals("Busca concluída. Selecione um equipamento para conectar.", portuguese.getString(R.string.discovery_finished))
        assertEquals("No Sonante devices found. You can add one manually.", english.getString(R.string.discovery_empty))
        assertEquals("Nenhum equipamento Sonante encontrado. Você pode adicionar um manualmente.", portuguese.getString(R.string.discovery_empty))
    }
}
