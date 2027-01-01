plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.compose.compiler)
    alias(libs.plugins.kotlin.serialization)
    alias(libs.plugins.ksp)
}

// The app has the version of the server. A release candidate comes before its release: 1.2.3-rc.4 is 1020304, 1.2.3 is 10203099.
val version = providers.environmentVariable("CFBRELLO_VERSION").orNull
    ?: Regex("""(?m)^version = "(.+)"""").find(providers.fileContents(rootProject.layout.projectDirectory.file("../Cargo.toml")).asText.get())!!.groupValues[1]
val numbers = Regex("""(\d+)\.(\d+)\.(\d+)(?:-rc\.(\d+))?""").matchEntire(version)!!.groupValues.drop(1).map { it.toIntOrNull() }

android {
    namespace = "dev.cofob.cfbrello"
    compileSdk {
        version = release(37) { minorApiLevel = 1 }
    }
    defaultConfig {
        applicationId = "dev.cofob.cfbrello"
        minSdk = 30
        targetSdk = 37
        versionCode = ((numbers[0]!! * 100 + numbers[1]!!) * 100 + numbers[2]!!) * 100 + (numbers[3] ?: 99)
        versionName = version
    }
    // The key is not in the repository. Without it, the release is not signed.
    val keystore = providers.environmentVariable("CFBRELLO_KEYSTORE").orNull
    if (keystore != null) {
        signingConfigs.create("release") {
            storeFile = file(keystore)
            storePassword = providers.environmentVariable("CFBRELLO_KEYSTORE_PASSWORD").get()
            keyAlias = "cfbrello"
            keyPassword = storePassword
        }
    }
    buildTypes {
        debug { applicationIdSuffix = ".debug" }
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"))
            signingConfig = signingConfigs.findByName("release")
        }
    }
    buildFeatures.buildConfig = true
    lint {
        warningsAsErrors = true
        // New versions come with updates of the design system.
        disable += setOf("GradleDependency", "NewerVersionAvailable", "AndroidGradlePluginVersion")
        // Icons nearly always need a size, and only sometimes a modifier.
        disable += "ModifierParameter"
    }
    testOptions.unitTests {
        isIncludeAndroidResources = true
        // -Pscreenshots=<folder> stores pictures of the screens there.
        val folder = providers.gradleProperty("screenshots").getOrElse("")
        all { test ->
            test.systemProperty("screenshots", folder)
            test.systemProperty("roborazzi.test.record", folder.isNotEmpty())
        }
    }
    packaging.resources.excludes += "/META-INF/{AL2.0,LGPL2.1}"
}

ksp { arg("room.schemaLocation", "$projectDir/schemas") }

dependencies {
    implementation(libs.design.core)
    implementation(libs.design.markdown)
    implementation(platform(libs.compose.bom))
    implementation(libs.compose.material3)
    implementation(libs.navigationevent)
    implementation(libs.activity.compose)
    implementation(libs.core)
    implementation(libs.browser)
    implementation(libs.lifecycle.compose)
    implementation(libs.lifecycle.process)
    implementation(libs.window)
    implementation(libs.room.runtime)
    ksp(libs.room.compiler)
    implementation(libs.work)
    implementation(libs.glance)
    implementation(libs.okhttp)
    implementation(libs.okhttp.sse)
    implementation(libs.coil.compose)
    implementation(libs.coil.okhttp)
    implementation(libs.serialization.json)
    implementation(libs.coroutines)
    implementation(libs.firebase.messaging)
    testImplementation(platform(libs.compose.bom))
    testImplementation(libs.compose.ui.test)
    testImplementation(libs.coroutines.test)
    testImplementation(libs.junit)
    testImplementation(libs.okhttp.mockwebserver)
    testImplementation(libs.robolectric)
    testImplementation(libs.roborazzi)
    testImplementation(libs.roborazzi.compose)
    testImplementation(libs.test.core)
    testImplementation(libs.work.testing)
    debugImplementation(libs.compose.ui.test.manifest)
}
