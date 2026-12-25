package com.spizganed.lenny

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class UpdatesTest {
    private fun raw(tag: String, draft: Boolean = false, pre: Boolean = false, apk: String = "$RELEASES/download/$tag/Lenny.apk") =
        """{"tag_name":"$tag","draft":$draft,"prerelease":$pre,"body":"## New\r\n- **Fast** `x`\n","id":1,"assets":[{"name":"SHA256SUMS","browser_download_url":"x"},{"name":"Lenny.apk","browser_download_url":"$apk"}]}"""

    private fun newest(current: String, vararg list: String) = Updates.newest(list.joinToString(",", "[", "]"), current)

    @Test fun onlyANewerStableReleaseCounts() {
        assertNull(newest("2.0.0", raw("v1.9.9"), raw("v2.0.0"), raw("v3.0.0", draft = true), raw("v3.0.0", pre = true), raw("v2.1.0-rc.1"), raw("nightly")))
        assertEquals("2.10.0", newest("2.0.0", raw("v1.0.1"), raw("v2.9.9"), raw("v2.10.0"))?.version)
        assertEquals("2.0.0", newest("2.0.0-dev", raw("v2.0.0"))?.version)
    }

    @Test fun notesArePlainAndTheAppIsOurs() {
        assertEquals(Release("2.1.0", "New\n- Fast x", "$RELEASES/download/v2.1.0/Lenny.apk"), newest("2.0.0", raw("v2.1.0")))
        assertNull(newest("2.0.0", raw("v2.1.0", apk = "https://example.com/Lenny.apk")))
    }
}
