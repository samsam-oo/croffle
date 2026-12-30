package app.croffle.client

/** One system Back at a time; a page read must not outlive its foreground host. */
internal class TabBackNavigation(
    private val readRoot: ((Boolean) -> Unit) -> Unit,
    private val rootBack: () -> Unit,
    private val detailBack: () -> Unit,
) {
    private var pending = false
    private var revision = 0L

    fun back() {
        if (pending) return
        pending = true
        val request = ++revision
        readRoot { root ->
            if (!pending || revision != request) return@readRoot
            pending = false
            if (root) rootBack() else detailBack()
        }
    }

    fun cancel() {
        pending = false
    }
}
