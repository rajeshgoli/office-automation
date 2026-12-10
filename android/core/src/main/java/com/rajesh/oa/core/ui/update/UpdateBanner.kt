package com.rajesh.oa.core.ui.update

import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.rajesh.oa.core.ui.theme.Emerald
import com.rajesh.oa.core.ui.theme.TextPrimary
import com.rajesh.oa.core.ui.theme.TextSecondary

@Composable
fun UpdateAvailableBanner(
    versionName: String,
    uploadedAt: String?,
    installing: Boolean,
    onDismiss: () -> Unit,
    onInstall: () -> Unit,
) {
    val shape = RoundedCornerShape(20.dp)

    Surface(
        modifier = Modifier.fillMaxWidth(),
        shape = shape,
        color = Emerald.copy(alpha = 0.12f),
        contentColor = TextPrimary,
        tonalElevation = 0.dp,
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .border(1.dp, Emerald.copy(alpha = 0.35f), shape)
                .padding(16.dp),
        ) {
            Text(
                text = "Update available",
                style = MaterialTheme.typography.titleMedium,
                color = TextPrimary,
            )
            Spacer(Modifier.height(4.dp))
            Text(
                text = buildString {
                    append("Version ")
                    append(versionName)
                    append(" is ready to install.")
                    if (!uploadedAt.isNullOrBlank()) {
                        append(" Uploaded ")
                        append(uploadedAt)
                        append(".")
                    }
                },
                style = MaterialTheme.typography.bodySmall,
                color = TextSecondary,
            )
            Spacer(Modifier.height(12.dp))
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.End,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                TextButton(onClick = onDismiss, enabled = !installing) {
                    Text("Dismiss")
                }
                Spacer(Modifier.width(8.dp))
                OutlinedButton(onClick = onInstall, enabled = !installing) {
                    if (installing) {
                        CircularProgressIndicator(
                            modifier = Modifier.size(16.dp),
                            strokeWidth = 2.dp,
                            color = Emerald,
                        )
                        Spacer(Modifier.width(8.dp))
                        Text("Downloading...")
                    } else {
                        Text("Install Update")
                    }
                }
            }
        }
    }
}
