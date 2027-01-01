package dev.cofob.cfbrello.data

/** `#123` in a description or a comment is a link to card 123. The server and the web page have the same rule. */
/** `@anna` tells Anna about the text. The server and the web page have the same rule. */
private const val PERSON = """(?<![\p{L}\p{N}_@/.+-])@([a-zA-Z0-9_.-]*[a-zA-Z0-9])"""
private const val CARD = """(?<![\p{L}\p{N}_#&/])#([0-9]{1,15})(?![\p{L}\p{N}_])"""

data class Mention(val range: IntRange, val id: Long)

private val MENTION = Regex(CARD)

/** A card in the first group, or a person in the second one. */
val LINKS = Regex("$CARD|$PERSON")

fun mentions(text: String): List<Mention> =
    MENTION.findAll(text).map { Mention(it.range, it.groupValues[1].toLong()) }.toList()

/** The cards on the device whose description or comments mention a card. The last changed ones come first. */
fun AppState.mentionedIn(id: Long): List<Card> {
    fun has(text: String) = mentions(text).any { it.id == id }
    return cards.values
        .filter { card -> card.id != id && (has(card.description) || card.discussion.any { has(it.body) }) }
        .sortedByDescending { it.updatedAt }
}
