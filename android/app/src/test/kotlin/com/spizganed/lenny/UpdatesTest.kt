package com.spizganed.lenny

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class UpdatesTest {
    private fun raw(tag: String, draft: Boolean = false, pre: Boolean = false, page: String = "$RELEASES/tag/$tag") =
        """{"tag_name":"$tag","draft":$draft,"prerelease":$pre,"body":"## New\r\n- **Fast** `x`\n","html_url":"$page","id":1}"""

    private fun newest(current: String, vararg list: String) = Updates.newest(list.joinToString(",", "[", "]"), current)

    @Test fun onlyANewerStableReleaseCounts() {
        assertNull(newest("2.0.0", raw("v1.9.9"), raw("v2.0.0"), raw("v3.0.0", draft = true), raw("v3.0.0", pre = true), raw("v2.1.0-rc.1"), raw("nightly")))
        assertEquals("2.10.0", newest("2.0.0", raw("v1.0.1"), raw("v2.9.9"), raw("v2.10.0"))?.version)
        assertEquals("2.0.0", newest("2.0.0-dev", raw("v2.0.0"))?.version)
    }

    @Test fun notesArePlainAndThePageIsOurs() {
        assertEquals(Release("2.1.0", "New\n- Fast x", "$RELEASES/tag/v2.1.0"), newest("2.0.0", raw("v2.1.0")))
        assertEquals(RELEASES, newest("2.0.0", raw("v2.1.0", page = "https://example.com"))?.page)
    }
}
